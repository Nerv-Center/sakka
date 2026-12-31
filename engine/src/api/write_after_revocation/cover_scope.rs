//! A cover names a media file by its full name, space prefix included, and
//! the site build draws a post's or a space's cover into that page's public
//! social card. These tests check that an account cannot put a file of a
//! space it holds no role in onto a public card: the request is refused, or
//! the card does not show the file.

use super::restore::wait_for_builds;
use super::world::{Actor, CATEGORY, DEFAULT_THEME, PRIVATE_SPACE, PUBLIC_SPACE, World, send_json};
use crate::api::rbac_http_test::{create_test_user, grant_space_role};
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use sakka_content::content::source_envelope::{DocumentDraft, SourceEnvelope};
use sakka_db::post_documents::{CreateDocumentRequest, SaveMode};
use sakka_db::users::Role;
use tower::ServiceExt;

mod moved_files;
mod rebuild_checks;
mod save_checks;

/// A file of the private space, readable only with a role there.
const PRIVATE_IMAGE: &str = "waw-private/cover-red.png";
/// A file of the public space.
const PUBLIC_IMAGE: &str = "waw-public/cover-blue.png";
/// A name in the public space with no file behind it.
const MISSING_IMAGE: &str = "waw-public/missing.png";
const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];

#[tokio::test]
async fn a_plain_name_cover_with_a_private_row_is_refused() {
    let world = World::build().await;
    world.install_default_theme(DEFAULT_THEME);
    let name = "private-red.png";
    world
        .seed_media(name, &solid_png(RED), "image/png", Actor::Writer)
        .await;
    sakka_db::media::set_visibility(&world.state.pool, name, true)
        .await
        .unwrap();

    let (status, _) = read(&world, &format!("/media/{name}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let writer = world.account(Actor::Writer).session.clone();
    let (status, _) = read(&world, &format!("/media/{name}"), Some(&writer)).await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = create_post(&world, &writer, "plain-private", name).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{status}: {body}");
    assert!(body.to_string().contains("is a private file"), "{body}");
}

#[tokio::test]
async fn a_private_file_of_the_public_space_is_refused() {
    let world = World::build().await;
    world.install_default_theme(DEFAULT_THEME);
    let name = "waw-public/hidden-red.png";
    world
        .seed_media(name, &solid_png(RED), "image/png", Actor::Writer)
        .await;
    sakka_db::media::set_visibility(&world.state.pool, name, true)
        .await
        .unwrap();

    let (status, _) = read(&world, &format!("/media/{name}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let writer = world.account(Actor::Writer).session.clone();
    let (status, _) = read(&world, &format!("/media/{name}"), Some(&writer)).await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = create_post(&world, &writer, "public-private", name).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{status}: {body}");
    assert!(body.to_string().contains("is a private file"), "{body}");
}

#[tokio::test]
async fn a_cover_made_private_after_saving_leaves_the_card() {
    let world = World::build().await;
    world.install_default_theme(DEFAULT_THEME);
    let name = "waw-public/flip-red.png";
    world
        .seed_media(name, &solid_png(RED), "image/png", Actor::Writer)
        .await;
    let writer = world.account(Actor::Writer).session.clone();
    let (status, body) = create_post(&world, &writer, "flip", name).await;
    assert!(status.is_success(), "create post: {status} {body}");
    wait_for_builds(&world).await;
    let page = format!("blogs/{PUBLIC_SPACE}/{CATEGORY}/flip");
    assert_eq!(card(&world, &page).await, Fill::Red);

    let (status, body) = send_json(
        &world.app,
        &writer,
        "PUT",
        &format!("/media-visibility/{name}"),
        Some(serde_json::json!({"is_private": true})),
    )
    .await;
    assert!(status.is_success(), "set private: {status} {body}");
    let (status, _) = read(&world, &format!("/media/{name}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    wait_for_builds(&world).await;
    assert_ne!(
        card(&world, &page).await,
        Fill::Red,
        "the card still shows a file anonymous readers now get 404 for"
    );
}

#[tokio::test]
async fn a_cover_moved_into_a_role_only_space_leaves_the_card() {
    let world = World::build().await;
    world.install_default_theme(DEFAULT_THEME);
    let name = "waw-public/move-red.png";
    world
        .seed_media(name, &solid_png(RED), "image/png", Actor::Writer)
        .await;
    let writer = world.account(Actor::Writer).session.clone();
    let (status, body) = create_post(&world, &writer, "moved", name).await;
    assert!(status.is_success(), "create post: {status} {body}");
    wait_for_builds(&world).await;
    let page = format!("blogs/{PUBLIC_SPACE}/{CATEGORY}/moved");
    assert_eq!(card(&world, &page).await, Fill::Red);

    world.grant_space_admin(Actor::Admin, PRIVATE_SPACE).await;
    let admin = world.account(Actor::Admin).session.clone();
    let (status, body) = send_json(
        &world.app,
        &admin,
        "POST",
        "/admin/media/move",
        Some(serde_json::json!({"from": name, "to": "waw-private/move-red.png"})),
    )
    .await;
    assert!(status.is_success(), "move media: {status} {body}");

    wait_for_builds(&world).await;
    assert_ne!(
        card(&world, &page).await,
        Fill::Red,
        "the card still shows a file moved into {PRIVATE_SPACE}"
    );
}

#[tokio::test]
async fn a_private_file_named_by_another_spelling_is_refused() {
    let world = World::build().await;
    world.install_default_theme(DEFAULT_THEME);
    let stored = "waw-public/spelled-red.png";
    let requested = "waw-public/SPELLED-RED.PNG";
    world
        .seed_media(stored, &solid_png(RED), "image/png", Actor::Writer)
        .await;
    sakka_db::media::set_visibility(&world.state.pool, stored, true)
        .await
        .unwrap();
    if !world
        .state
        .project_dir
        .join("media/waw-public/SPELLED-RED.PNG")
        .exists()
    {
        println!("case-sensitive filesystem: nothing to check");
        return;
    }

    let (status, _) = read(&world, &format!("/media/{requested}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let writer = world.account(Actor::Writer).session.clone();
    let (status, body) = create_post(&world, &writer, "spelled", requested).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{status}: {body}");
    assert!(body.to_string().contains("is a private file"), "{body}");
}

#[tokio::test]
async fn a_space_settings_cover_is_checked_like_the_space_route() {
    let world = World::build().await;
    world.install_default_theme(DEFAULT_THEME);
    let author = public_only(&world, "waw-public-settings-author", "author").await;
    seed_images(&world, &author).await;
    let admin = world.account(Actor::Admin).session.clone();

    let (status, body) = set_space_cover(&world, &admin, PUBLIC_IMAGE).await;
    assert!(status.is_success(), "control cover: {status} {body}");
    wait_for_builds(&world).await;
    assert_eq!(
        card(&world, &format!("blogs/{PUBLIC_SPACE}")).await,
        Fill::Blue
    );

    let (status, body) = send_json(
        &world.app,
        &admin,
        "PATCH",
        &format!("/settings/space/{PUBLIC_SPACE}"),
        Some(serde_json::json!({"cover": PRIVATE_IMAGE})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{status}: {body}");
    wait_for_builds(&world).await;
    assert_eq!(
        card(&world, &format!("blogs/{PUBLIC_SPACE}")).await,
        Fill::Blue
    );

    world.grant_space_admin(Actor::Admin, PRIVATE_SPACE).await;
    let (status, body) = send_json(
        &world.app,
        &admin,
        "PATCH",
        &format!("/settings/space/{PUBLIC_SPACE}"),
        Some(serde_json::json!({"cover": PRIVATE_IMAGE})),
    )
    .await;
    let expected = format!(
        "cover '{PRIVATE_IMAGE}' must be a file of space '{PUBLIC_SPACE}' or of a space anyone can read"
    );
    assert_eq!(status, StatusCode::BAD_REQUEST, "{status}: {body}");
    assert!(body.to_string().contains(&expected), "{body}");

    let (status, body) = send_json(
        &world.app,
        &admin,
        "PATCH",
        &format!("/settings/space/{PUBLIC_SPACE}"),
        Some(serde_json::json!({"cover": PUBLIC_IMAGE})),
    )
    .await;
    assert!(status.is_success(), "public cover: {status} {body}");
}

#[tokio::test]
async fn media_writes_queue_a_build() {
    let world = World::build().await;
    world.install_default_theme(DEFAULT_THEME);
    let names = [
        "waw-public/q-visibility.png",
        "waw-public/q-delete.png",
        "waw-public/q-bulk-delete.png",
        "waw-public/q-move.png",
        "waw-public/q-bulk-move.png",
    ];
    let bytes = solid_png(BLUE);
    for name in names {
        world
            .seed_media(name, &bytes, "image/png", Actor::Writer)
            .await;
    }
    world.grant_space_admin(Actor::Admin, PRIVATE_SPACE).await;
    let writer = world.account(Actor::Writer).session.clone();
    let admin = world.account(Actor::Admin).session.clone();

    assert_media_write_queues(
        &world,
        &writer,
        "PUT",
        "/media-visibility/waw-public/q-visibility.png",
        Some(serde_json::json!({"is_private": true})),
        "/media-visibility",
    )
    .await;
    assert_media_write_queues(
        &world,
        &writer,
        "DELETE",
        "/media/waw-public/q-delete.png",
        None,
        "/media/{filename}",
    )
    .await;
    assert_media_write_queues(
        &world,
        &admin,
        "POST",
        "/admin/media/bulk-delete",
        Some(serde_json::json!({
            "filenames": ["waw-public/q-bulk-delete.png"]
        })),
        "/admin/media/bulk-delete",
    )
    .await;
    assert_media_write_queues(
        &world,
        &admin,
        "POST",
        "/admin/media/move",
        Some(serde_json::json!({
            "from": "waw-public/q-move.png",
            "to": "waw-private/q-move.png"
        })),
        "/admin/media/move",
    )
    .await;
    assert_media_write_queues(
        &world,
        &admin,
        "POST",
        "/admin/media/bulk-move",
        Some(serde_json::json!({
            "filenames": ["waw-public/q-bulk-move.png"],
            "target_space": PRIVATE_SPACE
        })),
        "/admin/media/bulk-move",
    )
    .await;
}

async fn assert_media_write_queues(
    world: &World,
    session: &str,
    method: &str,
    uri: &str,
    body: Option<serde_json::Value>,
    route: &str,
) {
    // Each write starts with no build running, so it is not held behind the
    // previous write's build past the request timeout on a busy machine.
    wait_for_builds(world).await;
    let before = world.state.build_queue.requested();
    let (status, response) = send_json(&world.app, session, method, uri, body).await;
    assert!(status.is_success(), "{route}: {status} {response}");
    let after = world.state.build_queue.requested();
    assert_eq!(after, before + 1, "{route} queued no build");
}

/// Which cover colour fills more than half of a card. The card darkens its
/// cover, so a channel counts by being well above the other two, not by its
/// exact value.
#[derive(Debug, PartialEq, Eq)]
enum Fill {
    Red,
    Blue,
    Neither,
}

/// A post's cover from a space its author holds no role in never reaches the
/// post's public card.
#[tokio::test]
async fn a_post_cover_from_a_space_without_a_role_stays_off_the_card() {
    let world = World::build().await;
    world.install_default_theme(DEFAULT_THEME);
    let author = public_only(&world, "waw-public-author", "author").await;
    seed_images(&world, &author).await;

    let (status, body) = create_post(&world, &author, "public-cover", PUBLIC_IMAGE).await;
    assert!(status.is_success(), "control post: {status} {body}");
    let (status, body) = create_post(&world, &author, "missing-cover", MISSING_IMAGE).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "Media file not found");
    // The control posts' builds finish first, so the create below is not
    // held behind them past the request timeout on a busy machine.
    wait_for_builds(&world).await;
    let (status, body) = create_post(&world, &author, "private-cover", PRIVATE_IMAGE).await;
    wait_for_builds(&world).await;

    let page = |slug: &str| format!("blogs/{PUBLIC_SPACE}/{CATEGORY}/{slug}");
    assert_eq!(
        card(&world, &page("public-cover")).await,
        Fill::Blue,
        "a public cover fills its card"
    );
    if status.is_success() {
        assert_ne!(
            card(&world, &page("private-cover")).await,
            Fill::Red,
            "LEAKED: the public card of a post shows {PRIVATE_IMAGE}, which its author cannot read"
        );
    } else {
        assert!(
            status.is_client_error(),
            "the post with a {PRIVATE_SPACE} cover answered {status}: {body}"
        );
    }
}

/// A space cover from a space the site admin holds no role in never reaches
/// the space's public card. Only site admins update spaces.
#[tokio::test]
async fn a_space_cover_from_a_space_without_a_role_stays_off_the_card() {
    let world = World::build().await;
    world.install_default_theme(DEFAULT_THEME);
    let admin = world.account(Actor::Admin).session.clone();
    seed_images(&world, &admin).await;
    let page = format!("blogs/{PUBLIC_SPACE}");

    let (status, body) = set_space_cover(&world, &admin, PUBLIC_IMAGE).await;
    assert!(status.is_success(), "control cover: {status} {body}");
    wait_for_builds(&world).await;
    assert_eq!(
        card(&world, &page).await,
        Fill::Blue,
        "a public cover fills the space card"
    );

    let (status, body) = set_space_cover(&world, &admin, PRIVATE_IMAGE).await;
    wait_for_builds(&world).await;
    if status.is_success() {
        match card(&world, &page).await {
            Fill::Red => panic!(
                "LEAKED: the public card of {PUBLIC_SPACE} shows {PRIVATE_IMAGE}, which the site admin cannot read"
            ),
            Fill::Blue => panic!("the space card still shows the previous cover after the update"),
            Fill::Neither => {}
        }
    } else {
        assert!(
            status.is_client_error(),
            "the space cover from {PRIVATE_SPACE} answered {status}: {body}"
        );
    }
}

/// A managed post cannot take a cover from a space its author holds no role
/// in, and such a cover stored before saves checked it never reaches the
/// post's public card.
#[tokio::test]
async fn a_post_document_cover_from_a_space_without_a_role_stays_off_the_card() {
    let world = World::build().await;
    world.install_default_theme(DEFAULT_THEME);
    let pool = &world.state.pool;
    let (id, author) = create_test_user(pool, "waw-public-document-author", Role::User).await;
    grant_space_role(pool, id, PUBLIC_SPACE, "author").await;
    seed_images(&world, &author).await;

    let (status, body) = create_document(&world, &author, "document-refused", PRIVATE_IMAGE).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    let (status, body) = create_document(&world, &author, "document-public", PUBLIC_IMAGE).await;
    assert!(status.is_success(), "create document: {status} {body}");
    let public = body["postId"].as_str().expect("document post id");
    let private = store_document(&world, id, "document-private", PRIVATE_IMAGE).await;
    publish_document(&world, &author, public).await;
    publish_document(&world, &author, &private).await;
    wait_for_builds(&world).await;

    let page = |slug: &str| format!("blogs/{PUBLIC_SPACE}/{CATEGORY}/{slug}");
    assert_eq!(
        card(&world, &page("document-public")).await,
        Fill::Blue,
        "a document cover of the post's own space fills its card"
    );
    assert_eq!(
        card(&world, &page("document-private")).await,
        Fill::Neither,
        "LEAKED: the public card of a document post shows {PRIVATE_IMAGE}, which its author cannot read"
    );
}

#[tokio::test]
async fn a_readable_cover_from_another_private_space_is_refused() {
    let world = World::build().await;
    world.install_default_theme(DEFAULT_THEME);
    world
        .seed_media(PRIVATE_IMAGE, &solid_png(RED), "image/png", Actor::Writer)
        .await;
    world
        .seed_media(PUBLIC_IMAGE, &solid_png(BLUE), "image/png", Actor::Writer)
        .await;

    let writer = world.account(Actor::Writer).session.clone();
    let (status, body) = create_post(&world, &writer, "readable-private", PRIVATE_IMAGE).await;
    let expected = format!(
        "cover '{PRIVATE_IMAGE}' must be a file of space '{PUBLIC_SPACE}' or of a space anyone can read"
    );
    assert_eq!(status, StatusCode::BAD_REQUEST, "{status}: {body}");
    assert!(body.to_string().contains(&expected), "{body}");

    world.grant_space_admin(Actor::Admin, PRIVATE_SPACE).await;
    let admin = world.account(Actor::Admin).session.clone();
    let (status, body) = set_space_cover(&world, &admin, PRIVATE_IMAGE).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{status}: {body}");
    assert!(body.to_string().contains(&expected), "{body}");

    let (status, body) = create_post(&world, &writer, "own-cover", PUBLIC_IMAGE).await;
    assert!(status.is_success(), "control post: {status} {body}");
}

#[tokio::test]
async fn a_post_cover_must_be_a_media_file_name() {
    let world = World::build().await;
    let writer = world.account(Actor::Writer).session.clone();
    let (status, body) = create_post(&world, &writer, "bad-name", "../outside.png").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{status}: {body}");
}

/// A plain account holding `role` in the public space only; its session.
async fn public_only(world: &World, username: &str, role: &str) -> String {
    let (id, session) = create_test_user(&world.state.pool, username, Role::User).await;
    grant_space_role(&world.state.pool, id, PUBLIC_SPACE, role).await;
    session
}

/// Store the two cover files, then check that the private space's author
/// reads the private one and `session` does not.
async fn seed_images(world: &World, session: &str) {
    world
        .seed_media(PRIVATE_IMAGE, &solid_png(RED), "image/png", Actor::Writer)
        .await;
    world
        .seed_media(PUBLIC_IMAGE, &solid_png(BLUE), "image/png", Actor::Writer)
        .await;
    let media = format!("/media/{PRIVATE_IMAGE}");
    let writer = world.account(Actor::Writer).session.clone();
    let (status, _) = read(world, &media, Some(&writer)).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the author of {PRIVATE_SPACE} reads {PRIVATE_IMAGE}"
    );
    let (status, _) = read(world, &media, Some(session)).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "an account without a role in {PRIVATE_SPACE} reads {PRIVATE_IMAGE}"
    );
}

/// Create the published post `slug` in the public space as `session`, with
/// `cover`.
async fn create_post(
    world: &World,
    session: &str,
    slug: &str,
    cover: &str,
) -> (StatusCode, serde_json::Value) {
    send_json(
        &world.app,
        session,
        "POST",
        &format!("/spaces/{PUBLIC_SPACE}/{CATEGORY}/posts"),
        Some(serde_json::json!({
            "title": slug,
            "slug": slug,
            "body": "Body.",
            "draft": false,
            "cover": cover,
        })),
    )
    .await
}

/// Set the public space's cover to `cover` as `session`.
async fn set_space_cover(
    world: &World,
    session: &str,
    cover: &str,
) -> (StatusCode, serde_json::Value) {
    send_json(
        &world.app,
        session,
        "PUT",
        &format!("/spaces/{PUBLIC_SPACE}"),
        Some(serde_json::json!({ "cover": cover })),
    )
    .await
}

/// The managed post `slug` with `cover`.
fn document(slug: &str, cover: &str) -> DocumentDraft {
    let source = format!(
        "---\ntitle = \"{slug}\"\ndate = \"2026-10-27\"\ncover = \"{cover}\"\n---\nBody.\n"
    );
    SourceEnvelope::parse(source)
        .expect("document source")
        .draft()
}

/// Create the managed post `slug` in the public space as `session`, with
/// `cover`.
async fn create_document(
    world: &World,
    session: &str,
    slug: &str,
    cover: &str,
) -> (StatusCode, serde_json::Value) {
    send_json(
        &world.app,
        session,
        "POST",
        "/spaces/waw-public/post-documents",
        Some(serde_json::json!({
            "requestId": uuid::Uuid::new_v4().to_string(),
            "draftSessionId": uuid::Uuid::new_v4().to_string(),
            "category": CATEGORY,
            "slug": slug,
            "document": document(slug, cover),
        })),
    )
    .await
}

/// Store the managed post `slug` of `user_id` with `cover`, past the route's
/// check of the cover; its id.
async fn store_document(world: &World, user_id: i64, slug: &str, cover: &str) -> String {
    let writer = sakka_db::test_support::writer(&world.state.pool, user_id).await;
    let request = CreateDocumentRequest {
        mode: SaveMode::default(),
        space: PUBLIC_SPACE.to_owned(),
        category: CATEGORY.to_owned(),
        slug: Some(slug.to_owned()),
        title_slug: None,
        request_id: uuid::Uuid::new_v4().to_string(),
        draft_session_id: uuid::Uuid::new_v4().to_string(),
        document: document(slug, cover),
    };
    sakka_db::post_documents::create_document(&world.state.pool, writer.grant(), request)
        .await
        .expect("stored document")
        .post_id
}

/// Publish the first revision of the managed post `post_id` as `session`.
async fn publish_document(world: &World, session: &str, post_id: &str) {
    let (status, body) = send_json(
        &world.app,
        session,
        "POST",
        &format!("/post-documents/{post_id}/publish"),
        Some(serde_json::json!({
            "expectedRevision": "1",
            "requestId": uuid::Uuid::new_v4().to_string(),
        })),
    )
    .await;
    assert!(
        status.is_success(),
        "publish document {post_id}: {status} {body}"
    );
}

/// The social card of `page`, a route of the published site, read without a
/// session. Panics unless it is served.
async fn card(world: &World, page: &str) -> Fill {
    let (status, bytes) = read(world, &format!("/{page}/og-image.png"), None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "card of {page}: {}",
        String::from_utf8_lossy(&bytes)
    );
    fill(&bytes)
}

/// GET `uri` from the reader routes (media files and the published site),
/// with `session` as the cookie when given.
async fn read(world: &World, uri: &str, session: Option<&str>) -> (StatusCode, Vec<u8>) {
    let mut request = Request::builder().uri(uri);
    if let Some(session) = session {
        request = request.header(header::COOKIE, format!("sakka_session={session}"));
    }
    let response = crate::serve::test_public_site(world.state.clone())
        .oneshot(request.body(Body::empty()).expect("reader request"))
        .await
        .expect("reader router");
    let status = response.status();
    let body = response
        .into_body()
        .collect()
        .await
        .expect("reader body")
        .to_bytes();
    (status, body.to_vec())
}

/// A 64x64 PNG of one colour.
fn solid_png(colour: [u8; 3]) -> Vec<u8> {
    const SIDE: u32 = 64;
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, SIDE, SIDE);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("png header");
    let pixels: Vec<u8> = (0..SIDE * SIDE).flat_map(|_| colour).collect();
    writer.write_image_data(&pixels).expect("png pixels");
    writer.finish().expect("png end");
    bytes
}

/// The cover colour filling more than half of `card`, a PNG.
fn fill(card: &[u8]) -> Fill {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(card));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().expect("card header");
    let mut pixels = vec![0; reader.output_buffer_size().expect("card size")];
    let info = reader.next_frame(&mut pixels).expect("card pixels");
    let samples = info.color_type.samples();
    assert!(
        samples >= 3,
        "the card has no colour: {:?}",
        info.color_type
    );
    let (mut red, mut blue, mut total) = (0_usize, 0_usize, 0_usize);
    for pixel in pixels[..info.buffer_size()].chunks_exact(samples) {
        let (r, g, b) = (pixel[0], pixel[1], pixel[2]);
        total += 1;
        if r >= 80 && g <= 30 && b <= 30 {
            red += 1;
        }
        if b >= 80 && r <= 30 && g <= 30 {
            blue += 1;
        }
    }
    if red * 2 > total {
        Fill::Red
    } else if blue * 2 > total {
        Fill::Blue
    } else {
        Fill::Neither
    }
}
