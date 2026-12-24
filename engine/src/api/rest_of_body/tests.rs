//! Refused requests over real connections, one test per way a route takes its
//! body in. The media upload has its own beside its other tests.

use super::*;
use crate::api::rbac_http_test::{create_test_user, grant_space_role, make_state, seed_space};
use axum::Router;
use axum::http::{Method, Request, StatusCode};
use sakka_db::test_support::HANG_LIMIT;
use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tower::ServiceExt;

/// More than the send and receive buffers of a connection hold.
pub(in crate::api) const LARGE: usize = 12 * 1024 * 1024;

/// The routes and limits of the running server.
fn server(state: &Arc<AppState>) -> Router {
    crate::api::apply_global_limits(
        Router::new().nest("/api", crate::api::router(state.clone())),
        state.clone(),
    )
}

/// A client that sends its whole request before it reads the answer.
pub(in crate::api) struct Client(TcpStream);

impl Client {
    /// Connects to [`server`].
    pub(in crate::api) async fn connect(state: &Arc<AppState>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = server(state).into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self(TcpStream::connect(address).await.unwrap())
    }

    pub(in crate::api) async fn exchange(
        &mut self,
        head: &Request<()>,
        body: &[u8],
    ) -> (StatusCode, String) {
        self.send(head, body.len(), body).await;
        tokio::time::timeout(HANG_LIMIT, self.answer())
            .await
            .expect("the server did not answer")
            .expect("the answer could not be read")
    }

    /// Announces `length` bytes and sends `body`.
    async fn send(&mut self, head: &Request<()>, length: usize, body: &[u8]) {
        let mut lines = format!(
            "{} {} HTTP/1.1\r\nhost: localhost\r\ncontent-length: {}\r\n",
            head.method(),
            head.uri(),
            length
        );
        for (name, value) in head.headers() {
            lines += &format!("{name}: {}\r\n", value.to_str().unwrap());
        }
        lines += "\r\n";
        tokio::time::timeout(HANG_LIMIT, async {
            self.0.write_all(lines.as_bytes()).await?;
            self.0.write_all(body).await
        })
        .await
        .expect("the server stopped reading")
        .expect("the request could not be sent");
    }

    async fn answer(&mut self) -> std::io::Result<(StatusCode, String)> {
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(self.0.read_u8().await?);
        }
        let head = String::from_utf8(head).unwrap().to_ascii_lowercase();
        let length = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length: "))
            .map_or(0, |length| length.parse().unwrap());
        let mut body = vec![0; length];
        self.0.read_exact(&mut body).await?;
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        Ok((status, String::from_utf8(body).unwrap()))
    }
}

/// A project, and the head of a request by somebody every route lets in.
async fn signed_in(
    method: Method,
    path: &str,
    content_type: &str,
) -> (tempfile::TempDir, Arc<AppState>, Request<()>) {
    let project = tempfile::tempdir().unwrap();
    let state = make_state(project.path()).await;
    seed_space(&state.pool, project.path(), "blog", "public").await;
    let admin = sakka_db::users::Role::Admin;
    let (user, session) = create_test_user(&state.pool, "sender", admin).await;
    grant_space_role(&state.pool, user, "blog", "author").await;
    sakka_db::operators::grant(&state.pool, user).await.unwrap();
    let head = Request::builder()
        .method(method)
        .uri(path)
        .header("cookie", format!("sakka_session={session}"))
        .header("content-type", content_type)
        .body(())
        .unwrap();
    (project, state, head)
}

/// Sends a signed-in request with a body of [`LARGE`] bytes after `start`.
async fn refused(path: &str, content_type: &str, start: &str) -> (StatusCode, String) {
    let (_project, state, head) = signed_in(Method::POST, path, content_type).await;
    let mut body = start.as_bytes().to_vec();
    body.resize(start.len() + LARGE, b'x');
    Client::connect(&state).await.exchange(&head, &body).await
}

#[tokio::test]
async fn a_refused_font_form_is_answered_after_all_of_it_was_sent() {
    let start = "--fonts\r\nContent-Disposition: form-data; name=\"file\"; \
                 filename=\"font.exe\"\r\n\r\n";
    let form = "multipart/form-data; boundary=fonts";
    let (status, body) = refused("/api/themes/mine/fonts", form, start).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body.contains("Unsupported font format"), "{body}");
}

#[tokio::test]
async fn a_document_that_is_not_json_is_answered_after_all_of_it_was_sent() {
    let path = "/api/spaces/blog/post-documents";
    let (status, body) = refused(path, "text/plain", "").await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{body}");
}

#[tokio::test]
async fn a_client_that_asks_first_is_refused_without_being_told_to_send() {
    let path = "/api/spaces/blog/post-documents";
    let (_project, state, mut head) = signed_in(Method::POST, path, "text/plain").await;
    head.headers_mut()
        .insert("expect", "100-continue".parse().unwrap());
    let mut client = Client::connect(&state).await;
    client.send(&head, LARGE, b"").await;
    let ended = tokio::time::timeout(BODY_IDLE_TIMEOUT / 2, async {
        let (status, body) = client.answer().await.unwrap();
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{body}");
        client.0.read_u8().await
    });
    let more = ended.await.expect("the server waits for the body");
    assert!(more.is_err(), "the server sent more than the answer");
}

#[tokio::test]
async fn a_request_that_may_run_for_a_day_is_read_on_for_30_minutes() {
    let (_project, state, head) = signed_in(Method::DELETE, "/api/media/none.pdf", "").await;
    let (body, chunks) = tokio::sync::mpsc::channel::<std::io::Result<Bytes>>(1);
    let mut request =
        head.map(|()| Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(chunks)));
    request.extensions_mut().insert(crate::api::local_peer());
    server(&state).oneshot(request).await.unwrap();
    tokio::time::pause();
    let answered = Instant::now();
    while body.send(Ok("x".into())).await.is_ok() {
        assert!(answered.elapsed() < Duration::from_secs(1900));
        tokio::time::sleep(Duration::from_secs(20)).await;
    }
    assert!(answered.elapsed() > Duration::from_secs(1700));
}
