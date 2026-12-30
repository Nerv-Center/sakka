use super::*;
use axum::response::IntoResponse;
use std::sync::Arc;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[test]
fn initialize_uses_server_owned_html_settings() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    for options in [
        serde_json::Value::Null,
        serde_json::json!({
            "exportTarget": "paged", "exportPdf": "onType",
            "rootPath": "/outside", "typstExtraArgs": ["--root", "/outside"],
            "outputPath": "/outside/generated.pdf"
        }),
    ] {
        let msg = serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "initializationOptions": options, "capabilities": {} }
        });
        let rewritten = rewrite_initialize_root(msg.to_string().as_bytes(), &root).unwrap();
        let start = find_header_end(&rewritten).unwrap();
        let body: serde_json::Value = serde_json::from_slice(&rewritten[start..]).unwrap();
        assert_eq!(
            body["params"]["initializationOptions"],
            serde_json::json!({
                "exportTarget": "html", "exportPdf": "never"
            })
        );
        assert_eq!(
            body["params"]["rootUri"],
            crate::api::settings::path_to_file_uri(&root)
        );
        assert!(!body.to_string().contains("/outside"));
    }
}

async fn make_state(tmp: &std::path::Path) -> Arc<crate::serve::AppState> {
    let pool = sakka_db::test_support::pool().await;
    Arc::new(crate::serve::test_app_state(tmp, pool).await)
}

#[tokio::test]
async fn ordinary_user_cannot_read_lsp_binary_path() {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    let tmp = TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'Security test'\nbase_url = ''\n[server]\ndev_mode = false\n",
    )
    .unwrap();
    let state = make_state(tmp.path()).await;
    let user_id = sakka_db::users::create(
        &state.pool,
        "ordinary-lsp-viewer",
        "fake-password-hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &session, user_id, 3600)
        .await
        .unwrap();
    let admin_id = sakka_db::users::create(
        &state.pool,
        "lsp-status-admin",
        "fake-password-hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let admin_session = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &admin_session, admin_id, 3600)
        .await
        .unwrap();
    let app = crate::api::router(state);
    let request = Request::builder()
        .uri("/lsp/status")
        .header("cookie", format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    println!(
        "ordinary user /lsp/status: {status} {}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!String::from_utf8_lossy(&body).contains("tinymist"));

    let admin_request = Request::builder()
        .uri("/lsp/status")
        .header("cookie", format!("sakka_session={admin_session}"))
        .body(Body::empty())
        .unwrap();
    let admin_response = app.oneshot(admin_request).await.unwrap();
    assert_eq!(admin_response.status(), StatusCode::OK);
}

#[tokio::test]
async fn redeeming_a_ticket_returns_its_bound_space() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "alpha", "private").await;
    let user_id = sakka_db::users::create(
        &state.pool,
        "ticket-admin",
        "$argon2id$dummy_hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "alpha", "author")
        .await
        .unwrap();
    let raw = "rawtoken123";
    let session = "rawtoken-issuer-session";
    sakka_db::sessions::create(&state.pool, session, user_id, 3600)
        .await
        .unwrap();
    let hash = crate::api::auth::sha256_hex(raw);
    state.lsp_tickets.lock().await.insert(
        hash,
        LspTicket {
            expiry: std::time::Instant::now() + std::time::Duration::from_secs(60),
            user_id,
            space: "alpha".into(),
            credential_hash: crate::api::auth::sha256_hex(session),
        },
    );
    match authenticate_lsp_token(
        &state,
        crate::api::origin_from("127.0.0.1").0,
        crate::api::auth_quota::AttemptBudget(10),
        raw,
    )
    .await
    .unwrap()
    {
        Some(LspAuth::Space { slug: s, .. }) => assert_eq!(s, "alpha"),
        other => panic!("expected Space(alpha), got {:?}", other.map(|_| ())),
    }
    // single-use: gone after redemption
    assert!(state.lsp_tickets.lock().await.is_empty());
}

/// People who edit from one address behind a router share its attempts. Wrong
/// tokens from there must not keep out an editor with a ticket.
#[tokio::test]
async fn a_ticket_is_accepted_after_wrong_tokens_spent_the_attempts() {
    let tmp = TempDir::new().unwrap();
    let mut state = make_state(tmp.path()).await;
    Arc::get_mut(&mut state).unwrap().api_token_hash =
        Some(crate::api::auth::hash_password("instance-token").unwrap());
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "alpha", "private").await;
    let user_id = sakka_db::users::create(
        &state.pool,
        "ticket-admin",
        "$argon2id$dummy_hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "alpha", "author")
        .await
        .unwrap();
    let session = "spent-attempts-session";
    sakka_db::sessions::create(&state.pool, session, user_id, 3600)
        .await
        .unwrap();
    let ticket = "ticket-after-wrong-tokens";
    state.lsp_tickets.lock().await.insert(
        crate::api::auth::sha256_hex(ticket),
        LspTicket {
            expiry: std::time::Instant::now() + std::time::Duration::from_secs(60),
            user_id,
            space: "alpha".into(),
            credential_hash: crate::api::auth::sha256_hex(session),
        },
    );
    let present = |token: &'static str| {
        authenticate_lsp_token(
            &state,
            crate::api::origin_from("127.0.0.1").0,
            crate::api::auth_quota::AttemptBudget(1),
            token,
        )
    };
    assert!(present("wrong-token").await.unwrap().is_none());
    assert!(matches!(
        present("another-wrong-token").await,
        Err(crate::api::auth_quota::Refusal::Limited { .. })
    ));
    assert!(matches!(
        present(ticket).await,
        Ok(Some(LspAuth::Space { slug, .. })) if slug == "alpha"
    ));
}

#[tokio::test]
async fn revoked_space_writer_cannot_redeem_an_issued_ticket() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "alpha", "private").await;
    let user_id = sakka_db::users::create(
        &state.pool,
        "revoked-writer",
        "$argon2id$dummy_hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "alpha", "author")
        .await
        .unwrap();
    let session = "revoked-writer-session";
    sakka_db::sessions::create(&state.pool, session, user_id, 3600)
        .await
        .unwrap();

    let response = crate::api::auth::lsp_ticket(
        axum::extract::State(state.clone()),
        axum::Extension(crate::api::auth::AuthUser {
            id: user_id,
            username: "revoked-writer".into(),
            role: "user".into(),
        }),
        axum::http::HeaderMap::from_iter([(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {session}").parse().unwrap(),
        )]),
        axum::Json(crate::api::auth::LspTicketRequest {
            space: "alpha".into(),
        }),
    )
    .await
    .unwrap()
    .into_response();
    let body = axum::body::to_bytes(response.into_body(), 1024)
        .await
        .unwrap();
    let ticket = serde_json::from_slice::<serde_json::Value>(&body).unwrap()["ticket"]
        .as_str()
        .unwrap()
        .to_owned();

    sakka_db::permissions::delete(&state.pool, user_id, "alpha")
        .await
        .unwrap();
    assert!(
        authenticate_lsp_token(
            &state,
            crate::api::origin_from("127.0.0.1").0,
            crate::api::auth_quota::AttemptBudget(10),
            &ticket
        )
        .await
        .unwrap()
        .is_none(),
        "revoked writer's unexpired ticket must not authorize an LSP session"
    );
    assert!(state.lsp_tickets.lock().await.is_empty());

    sakka_db::permissions::set(&state.pool, user_id, "alpha", "author")
        .await
        .unwrap();
    let fresh = "fresh-writer-ticket";
    state.lsp_tickets.lock().await.insert(
        crate::api::auth::sha256_hex(fresh),
        LspTicket {
            expiry: std::time::Instant::now() + std::time::Duration::from_secs(60),
            user_id,
            space: "alpha".into(),
            credential_hash: crate::api::auth::sha256_hex(session),
        },
    );
    assert!(matches!(
        authenticate_lsp_token(
            &state,
            crate::api::origin_from("127.0.0.1").0,
            crate::api::auth_quota::AttemptBudget(10),
            fresh,
        )
        .await
        .unwrap(),
        Some(LspAuth::Space { slug: space, .. }) if space == "alpha"
    ));
}

#[tokio::test]
async fn logged_out_session_cannot_redeem_its_lsp_ticket() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "alpha", "private").await;
    let user_id = sakka_db::users::create(
        &state.pool,
        "logged-out-writer",
        "$argon2id$dummy_hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "alpha", "author")
        .await
        .unwrap();
    let session = "logged-out-writer-session";
    sakka_db::sessions::create(&state.pool, session, user_id, 3600)
        .await
        .unwrap();
    let ticket = "logged-out-writer-ticket";
    state.lsp_tickets.lock().await.insert(
        crate::api::auth::sha256_hex(ticket),
        LspTicket {
            expiry: std::time::Instant::now() + std::time::Duration::from_secs(60),
            user_id,
            space: "alpha".into(),
            credential_hash: crate::api::auth::sha256_hex(session),
        },
    );
    sakka_db::sessions::delete(&state.pool, session)
        .await
        .unwrap();

    assert!(
        authenticate_lsp_token(
            &state,
            crate::api::origin_from("127.0.0.1").0,
            crate::api::auth_quota::AttemptBudget(10),
            ticket
        )
        .await
        .unwrap()
        .is_none(),
        "a ticket must not outlive the session that issued it",
    );
}

async fn read_websocket_frame(stream: &mut tokio::net::TcpStream) -> (u8, Vec<u8>) {
    let mut header = [0u8; 2];
    stream.read_exact(&mut header).await.unwrap();
    let length = match header[1] & 0x7f {
        126 => {
            let mut bytes = [0u8; 2];
            stream.read_exact(&mut bytes).await.unwrap();
            u16::from_be_bytes(bytes) as usize
        }
        127 => panic!("unexpected oversized WebSocket frame"),
        length => length as usize,
    };
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body).await.unwrap();
    (header[0] & 0x0f, body)
}

#[tokio::test]
async fn active_lsp_session_closes_after_space_access_is_revoked() {
    use crate::compiler_process::tests::support::probe_path;
    use axum::{Router, extract::ws::WebSocketUpgrade, routing::get};

    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("content/alpha");
    std::fs::create_dir_all(&root).unwrap();
    let state = make_state(tmp.path()).await;
    let user_id = sakka_db::users::create(
        &state.pool,
        "active-writer",
        "$argon2id$dummy_hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, user_id, "alpha", "author")
        .await
        .unwrap();
    let session = "active-writer-session";
    sakka_db::sessions::create(&state.pool, session, user_id, 3600)
        .await
        .unwrap();

    let handler_state = state.clone();
    let image = probe_path();
    let app = Router::new().route(
        "/lsp",
        get(move |ws: WebSocketUpgrade| {
            let state = handler_state.clone();
            let image = image.clone();
            let root = root.clone();
            async move {
                let permit = state.lsp_semaphore.clone().acquire_owned().await.unwrap();
                ws.on_upgrade(move |socket| async move {
                    super::session::proxy_lsp(
                        socket,
                        image,
                        root,
                        state.project_dir.clone(),
                        LspAuth::Space {
                            user_id,
                            slug: "alpha".into(),
                            credential_hash: crate::api::auth::sha256_hex(session),
                            origin: crate::api::origin_from("127.0.0.1").0,
                        },
                        state.pool.clone(),
                        permit,
                    )
                    .await;
                })
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    let handshake = format!(
        "GET /lsp HTTP/1.1\r\nHost: {address}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(handshake.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    while !response.ends_with(b"\r\n\r\n") {
        let mut byte = [0u8];
        stream.read_exact(&mut byte).await.unwrap();
        response.push(byte[0]);
        assert!(response.len() < 4096);
    }
    assert!(response.starts_with(b"HTTP/1.1 101"));

    let initialize = serde_json::json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {"probe": "healthy", "capabilities": {}}
    })
    .to_string();
    assert!(initialize.len() < 126);
    let mask = [1u8, 2, 3, 4];
    let mut frame = vec![0x81, 0x80 | initialize.len() as u8];
    frame.extend(mask);
    frame.extend(
        initialize
            .bytes()
            .enumerate()
            .map(|(index, byte)| byte ^ mask[index % 4]),
    );
    stream.write_all(&frame).await.unwrap();
    let (opcode, reply) = tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        read_websocket_frame(&mut stream),
    )
    .await
    .unwrap();
    assert_eq!(opcode, 1);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&reply).unwrap()["id"],
        1
    );

    sakka_db::permissions::delete(&state.pool, user_id, "alpha")
        .await
        .unwrap();
    let (opcode, close_frame) = tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        read_websocket_frame(&mut stream),
    )
    .await
    .expect("revoked LSP session remained open");
    assert_eq!(opcode, 8, "revocation must close the WebSocket");
    assert_eq!(&close_frame[..2], &1008u16.to_be_bytes());
    server.abort();
}

#[test]
fn file_uri_to_path_rejects_a_non_empty_authority() {
    // file://host/... has no leading slash after the scheme → rejected,
    // not silently treated as a relative path.
    assert!(file_uri_to_path("file://evil-host/content/beta/secret.typ").is_none());
    // a local file:///... is accepted.
    assert!(file_uri_to_path("file:///legit/content/alpha/post.typ").is_some());
    // non-file scheme rejected.
    assert!(file_uri_to_path("untitled:Untitled-1").is_none());
}

#[cfg(unix)]
#[test]
fn file_uri_to_path_restores_the_absolute_unix_path() {
    // file:///abs/... must map back to the absolute "/abs/..." path, not a
    // relative one — else uri_within_root's starts_with(root) is always
    // false and the author's own didOpen gets dropped (Linux LSP breakage).
    let p = file_uri_to_path("file:///home/user/site/content/alpha/post.typ").unwrap();
    assert_eq!(
        p,
        std::path::PathBuf::from("/home/user/site/content/alpha/post.typ")
    );
}

#[test]
fn test_find_header_end_found() {
    // "Content-Length: 5" = 17 bytes, then \r\n\r\n at [17..21], so end = 21
    let buf = b"Content-Length: 5\r\n\r\nhello";
    assert_eq!(find_header_end(buf), Some(21));
}

#[test]
fn test_find_header_end_multiple_headers() {
    let buf = b"Content-Length: 3\r\nContent-Type: application/json\r\n\r\n{}x";
    let pos = find_header_end(buf).unwrap();
    assert_eq!(&buf[pos..pos + 3], b"{}x");
}

#[test]
fn test_find_header_end_not_found() {
    assert_eq!(find_header_end(b"Content-Length: 5\r\n"), None);
    assert_eq!(find_header_end(b""), None);
}

/// Regression: spawning the tinymist binary must NOT be controllable from
/// project-writable config (`sakka.toml`). Prior bug: `editor.tinymist_path`
/// in `sakka.toml` was honored, so an attacker with write access (via the
/// LSP write primitive, or any future bug exposing config writes to
/// non-admin users) could set `tinymist_path = "/bin/sh"` and obtain code
/// execution as the runtime user when LSP was triggered.
///
/// Fix: the only operator-controlled override is `SAKKA_TINYMIST_PATH`,
/// set at process launch; `sakka.toml` has no say. The `tinymist_path`
/// field is removed from `EditorConfig` so it cannot be re-introduced
/// silently.
///
/// This is a compile-time test: it asserts the foot-gun field is gone
/// from the public type. If anyone re-adds `tinymist_path` to
/// `EditorConfig`, the `_field_count` check below will fail to compile,
/// blocking the regression at PR-review time.
///
/// The behavioral path (env var → PathBuf, fallthrough to PATH) is not
/// unit-tested here because doing so requires mutating process-global
/// env vars, which is `unsafe` in Rust 2024 and forbidden by the
/// workspace `unsafe_code = "deny"` policy. The behavior is covered by
/// the type-level guarantee above plus the in-line documentation on
/// `resolve_tinymist`.
#[test]
fn test_resolve_tinymist_field_is_removed_from_config() {
    // If `EditorConfig` ever grows back a `tinymist_path` field, this
    // exhaustive struct-pattern match fails to compile and forces a
    // re-review. Keep this test even if it looks redundant.
    let c = sakka_content::config::EditorConfig::default();
    let sakka_content::config::EditorConfig { tinymist_lsp } = c;
    let _ = tinymist_lsp;
}

/// Defense-in-depth: even if the operator-controlled env var override
/// is absent, the PATH lookup must reject relative entries (such as
/// `.` from a misconfigured environment) so that an attacker cannot
/// drop a `tinymist` binary in the working directory.
#[test]
fn test_which_tinymist_rejects_relative_path_entries() {
    // We can't mutate $PATH (unsafe under the workspace lint), but we
    // can assert that any result returned by which_tinymist is absolute.
    if let Some(p) = which_tinymist() {
        assert!(
            p.is_absolute(),
            "which_tinymist must only return absolute paths"
        );
    }
}

#[test]
fn offline_tinymist_is_preferred_without_accepting_relative_search_paths() {
    let stock = TempDir::new().unwrap();
    let compatible = TempDir::new().unwrap();
    let stock_name = format!("tinymist{}", std::env::consts::EXE_SUFFIX);
    let offline_name = format!("tinymist-sakka{}", std::env::consts::EXE_SUFFIX);
    std::fs::write(stock.path().join(&stock_name), "stock").unwrap();
    std::fs::write(compatible.path().join(&offline_name), "offline").unwrap();
    let paths =
        std::env::join_paths([stock.path(), std::path::Path::new("."), compatible.path()]).unwrap();
    assert_eq!(
        which_tinymist_in(&paths),
        Some(compatible.path().join(offline_name))
    );
    assert!(which_tinymist_in(std::ffi::OsStr::new(".")).is_none());
}

#[test]
fn uri_within_root_rejects_parent_segments_even_if_the_result_is_inside() {
    let tmp = TempDir::new().unwrap();
    let root_dir = tmp.path().join("alpha");
    std::fs::create_dir_all(root_dir.join("posts")).unwrap();
    let root = root_dir.canonicalize().unwrap();
    let root_uri = crate::api::settings::path_to_file_uri(&root);

    for uri in [
        format!("{root_uri}/posts/../p.typ"),
        format!("{root_uri}/posts/%2e%2e/p.typ"),
        format!("{root_uri}/posts/%2E./p.typ"),
    ] {
        assert!(
            !uri_within_root(&uri, &root),
            "parent segment must be rejected: {uri}"
        );
    }
}

#[test]
fn uri_within_root_rejects_symlink_followed_by_parent_segment() {
    let tmp = TempDir::new().unwrap();
    let root_dir = tmp.path().join("content").join("alpha");
    let outside_dir = tmp.path().join("content").join("beta").join("nested");
    std::fs::create_dir_all(&root_dir).unwrap();
    std::fs::create_dir_all(&outside_dir).unwrap();
    let root = root_dir.canonicalize().unwrap();
    let link = root_dir.join("link");
    #[cfg(unix)]
    let symlink_result = std::os::unix::fs::symlink(&outside_dir, &link);
    #[cfg(windows)]
    let symlink_result = std::os::windows::fs::symlink_dir(&outside_dir, &link);
    if symlink_result.is_err() {
        return;
    }

    let root_uri = crate::api::settings::path_to_file_uri(&root);
    for uri in [
        format!("{root_uri}/link/../secret.typ"),
        format!("{root_uri}/link/%2e%2e/secret.typ"),
    ] {
        assert!(
            !uri_within_root(&uri, &root),
            "symlink and parent segment must be rejected: {uri}"
        );
    }
}

#[test]
fn uri_within_root_accepts_in_tree_and_rejects_escapes() {
    let tmp = TempDir::new().unwrap();
    let root_dir = tmp.path().join("alpha");
    std::fs::create_dir_all(root_dir.join("posts")).unwrap();
    let root = root_dir.canonicalize().unwrap();
    let inside = crate::api::settings::path_to_file_uri(&root.join("posts/p.typ"));
    assert!(uri_within_root(&inside, &root));
    // sibling space
    let outside = format!(
        "{}/../beta/secret.typ",
        crate::api::settings::path_to_file_uri(&root)
    );
    assert!(!uri_within_root(&outside, &root));
    // percent-encoded dot-dot
    let enc = format!(
        "{}/%2e%2e/beta/secret.typ",
        crate::api::settings::path_to_file_uri(&root)
    );
    assert!(!uri_within_root(&enc, &root));
    // non-file scheme / garbage
    assert!(!uri_within_root("untitled:Untitled-1", &root));
}

/// Regression: a symlinked directory inside the space root must not serve
/// as an escape hatch to files outside the root. `uri_within_root` must
/// reject both an existing file reachable via the symlink and an unsaved
/// buffer path that starts at the symlinked dir.
///
/// Skips gracefully when symlink creation fails (e.g. Windows without
/// Developer Mode / SeCreateSymbolicLinkPrivilege) so CI stays green.
#[test]
fn uri_within_root_rejects_symlink_escape() {
    let tmp = TempDir::new().unwrap();
    // content/alpha is the space root; content/beta contains the secret.
    let root_dir = tmp.path().join("content").join("alpha");
    let beta_dir = tmp.path().join("content").join("beta");
    std::fs::create_dir_all(&root_dir).unwrap();
    std::fs::create_dir_all(&beta_dir).unwrap();
    // Place a file in beta that should never be reachable from alpha.
    std::fs::write(beta_dir.join("secret.typ"), b"secret content").unwrap();
    let root = root_dir.canonicalize().unwrap();

    // Create a directory symlink: <root>/link -> <tmp>/content/beta
    let link_path = root_dir.join("link");
    #[cfg(unix)]
    let symlink_result = std::os::unix::fs::symlink(&beta_dir, &link_path);
    #[cfg(windows)]
    let symlink_result = std::os::windows::fs::symlink_dir(&beta_dir, &link_path);

    if symlink_result.is_err() {
        println!(
            "uri_within_root_rejects_symlink_escape: symlink creation failed \
             (probably no privilege on this platform/mode) — skipping"
        );
        return;
    }

    let root_uri = crate::api::settings::path_to_file_uri(&root);

    // Case 1: existing target through the symlink (file IS on disk).
    let via_existing = format!("{root_uri}/link/secret.typ");
    assert!(
        !uri_within_root(&via_existing, &root),
        "symlink escape to existing file must be rejected"
    );

    // Case 2: unsaved buffer path under the symlinked dir (file does NOT exist yet).
    let via_unsaved = format!("{root_uri}/link/new.typ");
    assert!(
        !uri_within_root(&via_unsaved, &root),
        "symlink escape to unsaved buffer path must be rejected"
    );
}

#[test]
fn rewrite_initialize_forces_root_and_passes_through_others() {
    let tmp = TempDir::new().unwrap();
    let root_dir = tmp.path().join("alpha2");
    std::fs::create_dir_all(&root_dir).unwrap();
    let root = root_dir.canonicalize().unwrap();
    let init = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"rootUri":"file:///evil/project","capabilities":{}}}"#;
    let out = rewrite_initialize_root(init, &root).expect("initialize is rewritten");
    let body = String::from_utf8(out).unwrap();
    assert!(body.contains("alpha2"), "rootUri forced to the scoped dir");
    assert!(!body.contains("/evil/project"), "client rootUri dropped");

    // Well-formedness: parse the rewritten JSON (strip LSP framing first)
    // and assert the rootUri is a valid file:// URI (no \\?\ leak, no
    // backslashes, no stray '?').
    let out_bytes = rewrite_initialize_root(init, &root).expect("initialize is rewritten");
    let header_end = find_header_end(&out_bytes).expect("framed output must have header");
    let parsed: serde_json::Value = serde_json::from_slice(&out_bytes[header_end..])
        .expect("rewritten body must be valid JSON");
    let root_uri = parsed["params"]["rootUri"]
        .as_str()
        .expect("params.rootUri must be a string");
    assert!(
        root_uri.starts_with("file:///"),
        "rootUri must start with exactly 'file:///' (got: {})",
        root_uri
    );
    assert!(
        !root_uri.contains('?'),
        "rootUri must not contain '?' (got: {})",
        root_uri
    );
    assert!(
        !root_uri.contains('\\'),
        "rootUri must not contain backslashes (got: {})",
        root_uri
    );

    // S5 regression: initializationOptions carrying a root must be stripped.
    let evil = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"rootUri":"file:///x","initializationOptions":{"typstExtraArgs":["--root","/evil/project"]},"capabilities":{"x":1}}}"#;
    let body2 = String::from_utf8(rewrite_initialize_root(evil, &root).unwrap()).unwrap();
    assert!(
        !body2.contains("typstExtraArgs"),
        "initializationOptions stripped"
    );
    assert!(
        !body2.contains("/evil/project"),
        "init-options root dropped"
    );
    assert!(
        body2.contains("capabilities"),
        "client capabilities preserved"
    );
    // a non-initialize message is left alone
    let other = br#"{"jsonrpc":"2.0","method":"textDocument/didChange","params":{}}"#;
    assert!(rewrite_initialize_root(other, &root).is_none());
}

/// Regression: on Windows, `canonicalize()` prepends the extended-length
/// path prefix `\\?\`. If `rewrite_initialize_root` does not strip it before
/// building the `file://` URI, the emitted `rootUri` is malformed —
/// `file:///?/R:/…` — which causes tinymist to enter single-file mode.
///
/// This test simulates the exact failure: it canonicalizes a real path on
/// disk (which on Windows yields a `\\?\`-prefixed verbatim path), passes
/// that canonical path to `rewrite_initialize_root`, then asserts the
/// emitted `params.rootUri` is a valid `file:///` URI with no `?` and no
/// backslashes.
#[cfg(windows)]
#[test]
fn rewrite_initialize_strips_verbatim_prefix_on_windows() {
    let tmp = TempDir::new().unwrap();
    let root_dir = tmp.path().join("winspace");
    std::fs::create_dir_all(&root_dir).unwrap();
    // On Windows, canonicalize() returns \\?\ verbatim extended-length paths.
    let root = root_dir.canonicalize().unwrap();
    assert!(
        root.to_string_lossy().starts_with(r"\\?\"),
        "canonicalize() on Windows must yield a \\?\\ prefix (got: {:?}); \
         if this assertion fails the OS behaviour has changed",
        root
    );

    let init = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"rootUri":"file:///client/supplied","capabilities":{}}}"#;
    let out = rewrite_initialize_root(init, &root).expect("initialize is rewritten");
    let header_end = find_header_end(&out).expect("framed output must have header");
    let parsed: serde_json::Value =
        serde_json::from_slice(&out[header_end..]).expect("rewritten body must be valid JSON");
    let root_uri = parsed["params"]["rootUri"]
        .as_str()
        .expect("params.rootUri must be a string");

    assert!(
        root_uri.starts_with("file:///"),
        "rootUri must start with exactly 'file:///' — \\\\?\\\\ prefix must be stripped (got: {})",
        root_uri
    );
    assert!(
        !root_uri.contains('?'),
        "rootUri must not contain '?' — \\\\?\\\\ prefix leaked into URI (got: {})",
        root_uri
    );
    assert!(
        !root_uri.contains('\\'),
        "rootUri must not contain backslashes (got: {})",
        root_uri
    );
}
