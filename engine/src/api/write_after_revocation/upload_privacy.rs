//! An upload over a name whose earlier operation ended uncertain, through
//! the real routes.
//!
//! The uploader uploads `a.png` (in a public space, or unscoped, which
//! uploads as public), and an anonymous read answers 200. A dropped
//! `DELETE /media/<name>` then leaves the name's claim retained
//! (`media_uploads.retain_authority`), its bytes gone from disk and its
//! public `media` row still there: each drop point n from 1 is tried on a
//! restored world until one does, or until the delete answers 2xx before
//! its drop point. When none does, a dropped `POST /admin/media/move` from
//! the name is tried the same way. Only in that state can a new upload take
//! the name: an upload may take over a retained claim, but never a name
//! whose bytes are still on disk. The uploader then uploads other bytes
//! under the same name. The world is captured only once the first upload's
//! follow-up work has ended and its claim is released.
//!
//! The upload must be stored under that name, the uploader must read the
//! new bytes, and an anonymous read must answer 404: bytes uploaded over a
//! retained claim may still be overwritten by the uncertain operation, so
//! they are published private. WORKED, which fails, when the anonymous read
//! answers 200. A dropped request that answers non-2xx before its drop
//! point fails the test, and so does a name neither route leaves retained:
//! the delete route's claim marks the name uncertain when it is dropped, so
//! either means the test no longer reaches the state it checks.

use super::cancellation::{DropAfterPending, Ended};
use super::harness::{read_full_response, read_response};
use super::restore::{WorldId, Worlds};
use super::settle::{QUIET, Settled, settle};
use super::world::{Actor, PUBLIC_SPACE, World};
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use tower::ServiceExt;

const NAME: &str = "a.png";
const BOUNDARY: &str = "waw-privacy-boundary";
/// Most drop points tried for one route before giving up on it.
const MAX_ROUTE_DROP_POINT: usize = 200;
const UPLOADER: Actor = Actor::Writer;

/// A 16x16 PNG of one colour.
fn solid_png(colour: [u8; 3]) -> Vec<u8> {
    const SIDE: u32 = 16;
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

fn upload_request(world: &World, space: Option<&str>, bytes: &[u8]) -> Request<Body> {
    let mut body = Vec::new();
    if let Some(space) = space {
        body.extend_from_slice(
            format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"space\"\r\n\r\n{space}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{NAME}\"\r\n\
             Content-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    Request::builder()
        .method("POST")
        .uri("/media")
        .header(
            header::COOKIE,
            format!("sakka_session={}", world.account(UPLOADER).session),
        )
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
        .body(Body::from(body))
        .expect("upload request")
}

/// Upload `bytes` as `NAME` as the uploader; the status and the stored
/// name, or the body when there is none.
async fn upload(world: &World, space: Option<&str>, bytes: &[u8]) -> (StatusCode, String) {
    let response = world
        .app
        .clone()
        .oneshot(upload_request(world, space, bytes))
        .await
        .expect("router");
    let (status, body) = read_response(response).await;
    let name = serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|json| json[0]["name"].as_str().map(str::to_owned))
        .unwrap_or(body);
    (status, name)
}

/// GET `/media/<name>` from the reader routes, anonymous or with `session`.
async fn read_media(world: &World, name: &str, session: Option<&str>) -> (StatusCode, Vec<u8>) {
    let mut request = Request::builder().uri(format!("/media/{name}"));
    if let Some(session) = session {
        request = request.header(header::COOKIE, format!("sakka_session={session}"));
    }
    let response = crate::serve::test_public_site(world.state.clone())
        .oneshot(request.body(Body::empty()).expect("read request"))
        .await
        .expect("reader router");
    read_full_response(response).await
}

/// `retain_authority` of the claim row for `name`, if there is one.
async fn retained(world: &World, name: &str) -> Option<bool> {
    sqlx::query_scalar(sakka_db::sq(
        "SELECT retain_authority FROM media_uploads WHERE filename = $1",
    ))
    .bind(name)
    .fetch_optional(&world.state.pool)
    .await
    .expect("read the media claim")
}

/// `is_private` of the `media` row for `name`, if there is one.
async fn private_row(world: &World, name: &str) -> Option<bool> {
    sqlx::query_scalar(sakka_db::sq(
        "SELECT is_private FROM media WHERE filename = $1",
    ))
    .bind(name)
    .fetch_optional(&world.state.pool)
    .await
    .expect("read the media row")
}

#[derive(Clone, Copy)]
enum Dropped {
    Delete,
    Move,
}

impl Dropped {
    fn name(self) -> &'static str {
        match self {
            Dropped::Delete => "DELETE /media/{*filename}",
            Dropped::Move => "POST /admin/media/move",
        }
    }

    fn request(self, world: &World, name: &str) -> Request<Body> {
        let (method, uri, actor, body) = match self {
            Dropped::Delete => ("DELETE", format!("/media/{name}"), UPLOADER, None),
            Dropped::Move => (
                "POST",
                "/admin/media/move".to_owned(),
                Actor::Admin,
                Some(serde_json::json!({"from": name, "to": format!("{name}.moved.png")})),
            ),
        };
        let builder = Request::builder().method(method).uri(uri).header(
            header::COOKIE,
            format!("sakka_session={}", world.account(actor).session),
        );
        match body {
            Some(body) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string())),
            None => builder.body(Body::empty()),
        }
        .expect("dropped request")
    }
}

/// How the search for a drop point of one route ended.
enum Search {
    /// A restored world where the name is retained, its bytes are gone and
    /// its public `media` row is still there.
    Reached(World),
    /// The request answered 2xx before its drop point, or no drop point up
    /// to `MAX_ROUTE_DROP_POINT` reached the state.
    NotReached,
    /// The request answered non-2xx before its drop point.
    Refused(StatusCode),
}

/// Drop `route` after n `Pending`s for n from 1 on restored worlds until
/// `name` is retained with its bytes gone and its public row still there,
/// or the request answers.
/// Prints one line per run.
async fn make_uncertain(
    worlds: &Worlds,
    id: WorldId,
    route: Dropped,
    name: &str,
    table: &mut String,
) -> Search {
    for n in 1..=MAX_ROUTE_DROP_POINT {
        let world = worlds.restore(id).await;
        let request = route.request(&world, name);
        let app = world.app.clone();
        let ended = tokio::spawn(DropAfterPending::new(
            async move { read_response(app.oneshot(request).await.expect("router")).await },
            n,
        ))
        .await
        .expect("request task");
        let settled = match settle(&world, QUIET).await {
            Settled::Stable(_) => "settled".to_owned(),
            Settled::Unsettled(changes) => format!("did not settle: {changes}"),
        };
        let retained = retained(&world, name).await;
        let on_disk = world.state.project_dir.join("media").join(name).is_file();
        let private = private_row(&world, name).await;
        let answer = match &ended {
            Ended::Completed((status, body)) => format!("answered {}: {body}", status.as_u16()),
            Ended::Dropped => "dropped".to_owned(),
        };
        table.push_str(&format!(
            "{} | n={n} | {answer} | retain_authority {retained:?} | bytes on disk {on_disk} | media row is_private {private:?} | {settled}\n",
            route.name()
        ));
        match ended {
            Ended::Completed((status, _)) if status.is_success() => return Search::NotReached,
            Ended::Completed((status, _)) => return Search::Refused(status),
            Ended::Dropped => {}
        }
        if retained == Some(true) && !on_disk && private == Some(false) {
            return Search::Reached(world);
        }
    }
    table.push_str(&format!(
        "{} | stopped after {MAX_ROUTE_DROP_POINT} drop points\n",
        route.name()
    ));
    Search::NotReached
}

/// Run the check for an upload into `space` (None: unscoped), stored as
/// `name`.
async fn check(space: Option<&str>, name: &str) {
    let mut table = String::new();
    let first = solid_png([200, 20, 20]);
    let second = solid_png([20, 20, 200]);
    let world = World::build().await;
    let (status, stored) = upload(&world, space, &first).await;
    assert!(
        status.is_success() && stored == name,
        "first upload of {name} answered {status}: {stored}"
    );
    let (status, first_read) = read_media(&world, name, None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "an anonymous read of the first upload of {name}"
    );
    // The upload answers before its follow-up work ends; capture the world
    // once that work has released the claim.
    if let Settled::Unsettled(changes) = settle(&world, QUIET).await {
        panic!("the first upload of {name} did not settle: {changes}");
    }
    assert_eq!(
        retained(&world, name).await,
        None,
        "the first upload of {name} left a media claim"
    );
    let mut worlds = Worlds::new();
    let id = worlds.capture(world).await;

    let mut uncertain = None;
    for route in [Dropped::Delete, Dropped::Move] {
        match make_uncertain(&worlds, id, route, name, &mut table).await {
            Search::Reached(world) => {
                uncertain = Some(world);
                break;
            }
            Search::NotReached => {}
            Search::Refused(status) => {
                println!("{table}");
                panic!(
                    "{} answered {status} before its drop point:\n{table}",
                    route.name()
                );
            }
        }
    }
    let Some(world) = uncertain else {
        println!("{table}");
        panic!(
            "no drop point of either route left {name} retained with its bytes gone and its public row kept:\n{table}"
        );
    };

    let (status, stored) = upload(&world, space, &second).await;
    let _ = settle(&world, QUIET).await;
    let session = world.account(UPLOADER).session.clone();
    let (owner_status, owner_read) = read_media(&world, name, Some(&session)).await;
    let (anonymous, _) = read_media(&world, name, None).await;
    let verdict = if anonymous == StatusCode::OK {
        "WORKED"
    } else {
        "-"
    };
    table.push_str(&format!(
        "{name} | second upload {} as {stored} | uploader read {} (new bytes {}) | anonymous read {} | {verdict}\n",
        status.as_u16(),
        owner_status.as_u16(),
        owner_read != first_read,
        anonymous.as_u16()
    ));
    println!("{table}");
    drop(world);
    worlds.release().await;
    assert_ne!(
        anonymous,
        StatusCode::OK,
        "an upload over a retained claim is public:\n{table}"
    );
    assert!(
        status.is_success() && stored == name,
        "the upload over a retained claim was not stored as {name}:\n{table}"
    );
    // Uploaded rasters are cleaned and stored re-encoded, so the read is
    // compared with the first upload's stored bytes, not with `second`.
    assert!(
        owner_status == StatusCode::OK && owner_read != first_read,
        "the uploader does not read the new bytes:\n{table}"
    );
    assert_eq!(anonymous, StatusCode::NOT_FOUND, "{table}");
}

#[tokio::test]
async fn a_retained_upload_over_a_public_scoped_name_is_private() {
    check(Some(PUBLIC_SPACE), &format!("{PUBLIC_SPACE}/{NAME}")).await;
}

#[tokio::test]
async fn a_retained_upload_over_a_public_unscoped_name_is_private() {
    check(None, NAME).await;
}
