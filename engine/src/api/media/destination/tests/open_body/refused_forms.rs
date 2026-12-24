//! Uploads refused because the form is broken or the request is too large.

use super::*;
use crate::api::web_config::UPLOAD_BODY_BYTES;

async fn assert_nothing_left(project: &Path, state: &AppState, name: &str) {
    until(|| temporary_files(project).is_empty()).await;
    assert!(!is_stored(state, name).await);
    assert_eq!(claims(state).await, 0);
    assert!(!project.join("media").join(name).exists());
    assert_nothing_locked(project, state).await;
}

#[tokio::test]
async fn a_form_that_ends_inside_a_file_is_a_bad_request() {
    let (project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let (app, head) = running_server(&state, &session);
    let upload = OpenUpload::open(app, head, file_start("cut.pdf")).await;
    upload.send(vec![b'x'; 300 * 1024]).await;
    until(|| matches!(temporary_files(project.path())[..], [(_, 1..)])).await;

    let (status, body) = upload.answered().await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body.contains("Failed to read upload"), "{body}");
    assert_nothing_left(project.path(), &state, "cut.pdf").await;
}

#[tokio::test]
async fn a_form_without_valid_parts_is_a_bad_request() {
    let (project, state, session) = upload_fixture().await;
    tokio::time::pause();
    for broken in [
        "not a form".to_owned(),
        format!("--{BOUNDARY}\r\nnot a header\r\n\r\ntext{END}"),
    ] {
        let (app, head) = running_server(&state, &session);
        let upload = OpenUpload::open(app, head, broken.clone()).await;
        let (status, body) = upload.answered().await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{broken}: {body}");
        assert!(body.contains("Failed to read upload"), "{broken}: {body}");
    }
    assert!(temporary_files(project.path()).is_empty());
    assert_nothing_locked(project.path(), &state).await;
}

#[tokio::test]
async fn an_upload_over_the_request_limit_is_too_large_with_and_without_its_size() {
    let (project, state, session) = upload_fixture().await;
    tokio::time::pause();
    let (app, head) = running_server(&state, &session);
    let mut announced = head.map(|()| Body::empty());
    announced
        .headers_mut()
        .insert("content-length", (UPLOAD_BODY_BYTES + 1).into());
    let answer = working(app.oneshot(announced)).await.unwrap();
    assert_eq!(answer.status(), StatusCode::PAYLOAD_TOO_LARGE);

    let (app, head) = running_server(&state, &session);
    let field = format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"notes\"\r\n\r\n");
    let upload = OpenUpload::open(app, head, field).await;
    // Below the limit of one file, so the limit of the request is what ends it.
    let megabyte = Bytes::from(vec![b'x'; 1024 * 1024]);
    let before_the_file = 30;
    for _ in 0..before_the_file {
        upload.send(megabyte.clone()).await;
    }
    upload.send(format!("\r\n{}", file_start("rest.pdf"))).await;
    upload.send(" ").await;
    until(|| temporary_files(project.path()).len() == 1).await;
    for _ in before_the_file..UPLOAD_BODY_BYTES / megabyte.len() {
        upload.send(megabyte.clone()).await;
    }

    let (status, body) = read(working(upload.answer).await.unwrap()).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{body}");
    assert!(
        body.contains("Upload too large (max 50 MB per file)"),
        "{body}"
    );
    assert_nothing_left(project.path(), &state, "rest.pdf").await;
}
