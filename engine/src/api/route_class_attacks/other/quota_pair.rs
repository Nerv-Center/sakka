//! Two API routers over one database, each built with the production
//! attempt budget for anonymous sign-in routes, so a test can spend the
//! budget on one server process and check that the other refuses.
//!
//! Test builds raise the budget of `crate::api::router` far above
//! production so ordinary tests never meet it; these routers take the
//! production value instead. Both trust their loopback peer as a proxy, so
//! a test on a real connection sets the client address with
//! `X-Forwarded-For`. Requests sent with `oneshot` carry their address in
//! `ConnectInfo`, as in the admission harness.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

use crate::api::admission_attacks::GLOBAL_TOKEN;

/// The production burst of anonymous sign-in attempts per client address.
pub(in crate::api::route_class_attacks) const ATTEMPT_BUDGET: u32 = 10;

pub(in crate::api::route_class_attacks) struct QuotaPair {
    _dir: tempfile::TempDir,
    pub(in crate::api::route_class_attacks) pool: sakka_db::Pool,
    pub(in crate::api::route_class_attacks) first: Router,
    pub(in crate::api::route_class_attacks) second: Router,
}

impl QuotaPair {
    /// Two routers over one fresh database, whose `sakka.toml` carries
    /// `extra_config`. The database holds no accounts.
    pub(in crate::api::route_class_attacks) async fn new(extra_config: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("sakka.toml"),
            format!("title = \"Quota Test\"\nbase_url = \"http://localhost\"\n{extra_config}"),
        )
        .unwrap();
        std::fs::create_dir_all(dir.path().join("content")).unwrap();
        let first_pool = sakka_db::test_support::concurrent_pool(dir.path()).await;
        let second_pool = sakka_db::test_support::reopen(&first_pool, dir.path()).await;
        let first = budgeted_router(dir.path(), first_pool.clone()).await;
        let second = budgeted_router(dir.path(), second_pool).await;
        Self {
            _dir: dir,
            pool: first_pool,
            first,
            second,
        }
    }

    /// A user with the admission harness password; returns its id.
    pub(in crate::api::route_class_attacks) async fn user(
        &self,
        username: &str,
        role: sakka_db::users::Role,
    ) -> i64 {
        let hash =
            crate::api::auth::hash_password(crate::api::admission_attacks::PASSWORD).unwrap();
        sakka_db::users::create(&self.pool, username, &hash, role)
            .await
            .unwrap()
    }
}

async fn budgeted_router(project_dir: &std::path::Path, pool: sakka_db::Pool) -> Router {
    let mut state = crate::serve::test_app_state(project_dir, pool).await;
    state.api_token_hash = Some(crate::api::auth::hash_password(GLOBAL_TOKEN).unwrap());
    state.trusted_proxies = Arc::new(crate::api::client_ip::TrustedProxies::from_strings(&[
        "127.0.0.1".to_owned(),
    ]));
    let state = Arc::new(state);
    crate::api::apply_global_limits(
        crate::api::routes::router_with_auth_quota_burst(state.clone(), ATTEMPT_BUDGET),
        state,
    )
}

/// The status and body of one request through `app`.
pub(in crate::api::route_class_attacks) async fn answer(
    app: &Router,
    request: Request<Body>,
) -> (StatusCode, String) {
    let response = tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        app.clone().oneshot(request),
    )
    .await
    .expect("request finished")
    .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8_lossy(&body).into_owned())
}

/// `app` served on a local listener until this value is dropped.
pub(in crate::api::route_class_attacks) struct Served {
    pub(in crate::api::route_class_attacks) address: SocketAddr,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub(in crate::api::route_class_attacks) async fn serve(app: Router) -> Served {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    Served { address, task }
}

/// Open `/lsp?token=` on a new connection to `served` as client `ip` and
/// return the response status. The WebSocket upgrade needs a real
/// connection, which `oneshot` cannot provide.
pub(in crate::api::route_class_attacks) async fn lsp_handshake(
    served: &Served,
    token: &str,
    ip: &str,
) -> StatusCode {
    let mut stream = tokio::net::TcpStream::connect(served.address)
        .await
        .unwrap();
    let handshake = format!(
        "GET /lsp?token={token} HTTP/1.1\r\nHost: localhost\r\nX-Forwarded-For: {ip}\r\n\
         Upgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(handshake.as_bytes()).await.unwrap();
    let mut head = Vec::new();
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        while !head.ends_with(b"\r\n\r\n") {
            let mut byte = [0u8];
            stream
                .read_exact(&mut byte)
                .await
                .expect("the server closed the connection before answering");
            head.push(byte[0]);
            assert!(head.len() < 8192, "response head too long");
        }
    })
    .await
    .expect("LSP response head");
    let line = String::from_utf8_lossy(&head);
    let code: u16 = line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("no status in {line:?}"));
    StatusCode::from_u16(code).unwrap()
}
