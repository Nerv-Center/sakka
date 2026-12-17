//! An upload over a name whose earlier operation ended uncertain, through
//! the real routes.
//!
//! The uploader uploads `a.png` (in a public space, or unscoped, which
//! uploads as public), and an anonymous read answers 200. The uploader then
//! deletes the name while every `audit_log` insert fails: the bytes are
//! deleted before the metadata transaction, the transaction fails, and the
//! name's claim stays retained for recovery (`media_uploads.retain_authority`)
//! with its public `media` row still there. Only in that state can a new
//! upload take the name: an upload may take over a retained claim, but never
//! a name whose bytes are still on disk. The uploader then uploads other
//! bytes under the same name. The first upload is checked only once its
//! follow-up work has ended and its claim is released.
//!
//! The upload must be stored under that name, the uploader must read the
//! new bytes, and an anonymous read must answer 404: bytes uploaded over a
//! retained claim may still be overwritten by the uncertain operation, so
//! they are published private. WORKED, which fails, when the anonymous read
//! answers 200. A delete that does not leave the name retained, with its
//! bytes gone and its public row kept, fails the test: the test then no
//! longer reaches the state it checks.

use super::harness::{read_full_response, read_response};
use super::settle::{QUIET, Settled, settle};
use super::world::{Actor, PUBLIC_SPACE, World};
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use tower::ServiceExt;

const NAME: &str = "a.png";
const BOUNDARY: &str = "waw-privacy-boundary";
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

/// `DELETE /media/<name>` as the uploader while every `audit_log` insert
/// fails; the status and the body.
async fn delete_failing_audit(world: &World, name: &str) -> (StatusCode, String) {
    let request = Request::builder()
        .method("DELETE")
        .uri(format!("/media/{name}"))
        .header(
            header::COOKIE,
            format!("sakka_session={}", world.account(UPLOADER).session),
        )
        .body(Body::empty())
        .expect("delete request");
    sakka_db::test_support::reject_write(&world.state.pool, "audit_log", "INSERT").await;
    let response = world.app.clone().oneshot(request).await.expect("router");
    let answer = read_response(response).await;
    sakka_db::test_support::allow_write(&world.state.pool, "audit_log", "INSERT").await;
    answer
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
    // The upload answers before its follow-up work ends; check the claim
    // once that work has released it.
    if let Settled::Unsettled(changes) = settle(&world, QUIET).await {
        panic!("the first upload of {name} did not settle: {changes}");
    }
    assert_eq!(
        retained(&world, name).await,
        None,
        "the first upload of {name} left a media claim"
    );
    let (status, body) = delete_failing_audit(&world, name).await;
    let settled = match settle(&world, QUIET).await {
        Settled::Stable(_) => "settled".to_owned(),
        Settled::Unsettled(changes) => format!("did not settle: {changes}"),
    };
    let retain_authority = retained(&world, name).await;
    let on_disk = world.state.project_dir.join("media").join(name).is_file();
    let private = private_row(&world, name).await;
    table.push_str(&format!(
        "DELETE /media/{{*filename}} with audit inserts failing | answered {}: {body} | retain_authority {retain_authority:?} | bytes on disk {on_disk} | media row is_private {private:?} | {settled}\n",
        status.as_u16()
    ));
    assert!(
        !status.is_success()
            && retain_authority == Some(true)
            && !on_disk
            && private == Some(false),
        "the delete did not leave {name} retained with its bytes gone and its public row kept:\n{table}"
    );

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
