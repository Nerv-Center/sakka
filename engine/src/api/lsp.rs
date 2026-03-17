use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use sakka_content::config::SiteConfig;
use crate::serve::AppState;

/// LSP-friendly stub of the Sakka helper library (no html.elem calls).
/// Injected into tinymist's workspace via `textDocument/didOpen` so that
/// `#import "sakka.typ": …` resolves without errors and function signatures
/// are available for type checking.
use sakka_content::compiler::typst_compiler::SAKKA_HELPERS_LSP;

/// Maximum LSP message size forwarded from WebSocket to tinymist stdin.
/// Legitimate LSP messages (completions, hover, diagnostics) are well under
/// 1 MB; 4 MB gives ample headroom for large document syncs.
const MAX_LSP_MSG_BYTES: usize = 4 * 1024 * 1024;

pub async fn lsp_ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    // WebSocket connections cannot carry the Authorization header, so we
    // accept the token as a `?token=` query parameter and apply the same
    // dual-path check as auth_middleware:
    //   1. sha256 session-token lookup (fast path, covers UI users)
    //   2. global bcrypt API token (slow path, covers CLI / scripts)
    // Dev mode (no api_token_hash) skips auth — consistent with auth_middleware.
    if state.api_token_hash.is_some() {
        let token = match params.get("token").map(String::as_str) {
            Some(t) => t,
            None => {
                return (
                    StatusCode::UNAUTHORIZED,
                    serde_json::json!({ "error": "missing token" }).to_string(),
                )
                    .into_response();
            }
        };

        // 1. LSP ticket (preferred path for browser users).
        //    A short-lived (60s) single-use token obtained via POST /api/auth/lsp-ticket.
        //    Redeemed and discarded here so it cannot be replayed even if the URL is logged.
        let ticket_ok = {
            let hash = crate::api::auth::sha256_hex(token);
            let mut tickets = state.lsp_tickets.lock().unwrap_or_else(|e| e.into_inner());
            let now = std::time::Instant::now();
            match tickets.get(&hash).copied() {
                Some(exp) if exp > now => {
                    tickets.remove(&hash); // single-use
                    true
                }
                Some(_) => {
                    tickets.remove(&hash); // expired — clean up
                    false
                }
                None => false,
            }
        };

        // 2. Session token fast path (covers clients that pass the session token directly).
        let session_ok = !ticket_ok
            && sakka_db::sessions::find_for_user(&state.pool, token)
                .await
                .ok()
                .flatten()
                .is_some();

        // 3. Global bcrypt API token (backwards compat for CLI/scripts).
        let api_ok = if !ticket_ok && !session_ok {
            if let Some(hash) = state.api_token_hash.as_deref() {
                let hash = hash.to_owned();
                let token = token.to_owned();
                tokio::task::spawn_blocking(move || {
                    bcrypt::verify(token, &hash).unwrap_or(false)
                }).await.unwrap_or(false)
            } else {
                false
            }
        } else {
            false
        };

        if !ticket_ok && !session_ok && !api_ok {
            return (
                StatusCode::UNAUTHORIZED,
                serde_json::json!({ "error": "invalid or missing token" }).to_string(),
            )
                .into_response();
        }
    }

    // Reject if no permits are available (too many concurrent LSP connections).
    let permit = match state.lsp_semaphore.clone().try_acquire_owned() {
        Ok(p) => p,
        Err(_) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                serde_json::json!({ "error": "too many concurrent LSP connections" }).to_string(),
            )
                .into_response();
        }
    };

    let config = match SiteConfig::load(&state.project_dir) {
        Ok(c) => c,
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                serde_json::json!({ "error": "failed to load config" }).to_string(),
            )
                .into_response();
        }
    };

    if !config.editor.tinymist_lsp {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            serde_json::json!({ "error": "tinymist LSP is disabled in settings" }).to_string(),
        )
            .into_response();
    }

    let tinymist_path = resolve_tinymist(&config.editor.tinymist_path);
    let Some(tinymist_path) = tinymist_path else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            serde_json::json!({
                "error": "tinymist binary not found; install it or set editor.tinymist_path in sakka.toml"
            })
            .to_string(),
        )
            .into_response();
    };

    let project_dir = state.project_dir.clone();
    ws.on_upgrade(move |socket| async move {
        // `permit` is held here and dropped when the connection ends,
        // releasing the slot for the next caller.
        let _permit = permit;
        proxy_lsp(socket, tinymist_path, project_dir).await;
    })
}

fn resolve_tinymist(configured: &Option<String>) -> Option<PathBuf> {
    if let Some(path) = configured {
        let p = PathBuf::from(path);
        return if p.is_file() { Some(p) } else { None };
    }
    which_tinymist()
}

fn which_tinymist() -> Option<PathBuf> {
    let name = if cfg!(windows) { "tinymist.exe" } else { "tinymist" };
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths).find_map(|dir| {
            // Skip relative PATH entries (e.g. ".", "") to prevent executing
            // an attacker-placed binary from the current working directory.
            if !dir.is_absolute() {
                return None;
            }
            let candidate = dir.join(name);
            if candidate.is_file() { Some(candidate) } else { None }
        })
    })
}

async fn proxy_lsp(mut socket: WebSocket, tinymist: PathBuf, project_dir: PathBuf) {
    use tokio::process::Command;
    use tokio::sync::mpsc;

    let mut cmd = Command::new(&tinymist);
    cmd.arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .current_dir(&project_dir);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let child = cmd.spawn();

    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            eprintln!("lsp: failed to spawn tinymist: {}", e);
            return;
        }
    };

    let mut stdin = child.stdin.take().expect("tinymist stdin");
    let stdout = child.stdout.take().expect("tinymist stdout");

    // Pipe deadlock prevention: stdout must be drained in its own task,
    // independently of whatever the WebSocket is doing.  If both ends block
    // waiting for the other to drain, we deadlock.
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    tokio::spawn(async move {
        let mut stdout = stdout;
        let mut buf = vec![0u8; 8192];
        let mut pending: Vec<u8> = Vec::new();
        loop {
            match stdout.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    pending.extend_from_slice(&buf[..n]);
                    loop {
                        let Some(header_end) = find_header_end(&pending) else { break };
                        let Some(len) = parse_content_length(&pending[..header_end]) else { break };
                        let frame_end = header_end + len;
                        if pending.len() < frame_end { break; }
                        let frame = pending[header_end..frame_end].to_vec();
                        pending.drain(..frame_end);
                        if let Ok(text) = String::from_utf8(frame) {
                            if tx.send(text).is_err() { return; }
                        }
                    }
                }
            }
        }
    });

    // Main loop: forward WS messages to stdin, forward stdout frames to WS.
    // select! here is safe because the stdout task always drains the pipe.
    let mut sakka_injected = false;
    loop {
        tokio::select! {
            // Direction A: WebSocket → tinymist stdin (add Content-Length framing)
            msg = socket.recv() => {
                match msg {
                    Some(Ok(Message::Text(t))) => {
                        if t.len() > MAX_LSP_MSG_BYTES { break; }
                        // Before the first textDocument/didOpen, inject sakka.typ
                        // so that `#import "sakka.typ": …` resolves correctly.
                        if !sakka_injected {
                            if let Some(inject) = maybe_inject_sakka(t.as_bytes()) {
                                if stdin.write_all(&inject).await.is_err() { break; }
                                sakka_injected = true;
                            }
                        }
                        let framed = lsp_frame(t.as_bytes());
                        if stdin.write_all(&framed).await.is_err() { break; }
                    }
                    Some(Ok(Message::Binary(b))) => {
                        if b.len() > MAX_LSP_MSG_BYTES { break; }
                        let framed = lsp_frame(&b);
                        if stdin.write_all(&framed).await.is_err() { break; }
                    }
                    _ => break,
                }
            }

            // Direction B: tinymist stdout (via channel) → WebSocket
            msg = rx.recv() => {
                match msg {
                    Some(text) => {
                        if socket.send(Message::Text(text.into())).await.is_err() { break; }
                    }
                    None => break,
                }
            }
        }
    }

    let _ = child.kill().await;
}

/// If `json` is a `textDocument/didOpen` notification, return a framed
/// `textDocument/didOpen` for the sibling `sakka.typ` virtual file.
///
/// tinymist resolves `#import "sakka.typ"` relative to the opened document,
/// so we derive the URI by replacing the filename in the document URI with
/// `sakka.typ` and provide the content from the embedded helper library.
fn maybe_inject_sakka(json: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(json).ok()?;
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    if v.get("method")?.as_str()? != "textDocument/didOpen" {
        return None;
    }
    let doc_uri = v["params"]["textDocument"]["uri"].as_str()?;
    let sakka_uri = derive_sakka_uri(doc_uri)?;
    let notification = serde_json::json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {
            "textDocument": {
                "uri": sakka_uri,
                "languageId": "typst",
                "version": 1,
                "text": SAKKA_HELPERS_LSP,
            }
        }
    });
    let body = notification.to_string();
    Some(lsp_frame(body.as_bytes()))
}

/// Replace the filename component of a `file://` URI with `sakka.typ`.
fn derive_sakka_uri(doc_uri: &str) -> Option<String> {
    let slash = doc_uri.rfind('/')?;
    Some(format!("{}/sakka.typ", &doc_uri[..slash]))
}

/// Wrap a raw JSON payload in LSP Content-Length framing for stdin.
fn lsp_frame(body: &[u8]) -> Vec<u8> {
    let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(body);
    out
}

/// Find the byte position after the `\r\n\r\n` header terminator.
fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| i + 4)
}

/// Extract `Content-Length: N` from the raw header bytes.
fn parse_content_length(header: &[u8]) -> Option<usize> {
    let text = std::str::from_utf8(header).ok()?;
    for line in text.lines() {
        if let Some(rest) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            return rest.trim().parse().ok();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn test_parse_content_length_basic() {
        let header = b"Content-Length: 42\r\n";
        assert_eq!(parse_content_length(header), Some(42));
    }

    #[test]
    fn test_parse_content_length_case_insensitive() {
        assert_eq!(parse_content_length(b"content-length: 7\r\n"), Some(7));
        assert_eq!(parse_content_length(b"CONTENT-LENGTH: 100\r\n"), Some(100));
    }

    #[test]
    fn test_parse_content_length_with_extra_headers() {
        let header = b"Content-Type: application/vscode-jsonrpc; charset=utf-8\r\nContent-Length: 99\r\n";
        assert_eq!(parse_content_length(header), Some(99));
    }

    #[test]
    fn test_parse_content_length_missing() {
        assert_eq!(parse_content_length(b"Content-Type: text/plain\r\n"), None);
        assert_eq!(parse_content_length(b""), None);
    }

    #[test]
    fn test_derive_sakka_uri_unix() {
        let uri = "file:///home/user/site/blog/posts/general/my-post.typ";
        assert_eq!(
            derive_sakka_uri(uri).unwrap(),
            "file:///home/user/site/blog/posts/general/sakka.typ"
        );
    }

    #[test]
    fn test_derive_sakka_uri_windows() {
        let uri = "file:///D:/mysite/blog/posts/general/my-post.typ";
        assert_eq!(
            derive_sakka_uri(uri).unwrap(),
            "file:///D:/mysite/blog/posts/general/sakka.typ"
        );
    }

    #[test]
    fn test_maybe_inject_sakka_on_did_open() {
        let msg = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": "file:///D:/site/blog/posts/general/my-post.typ",
                    "languageId": "typst",
                    "version": 1,
                    "text": "#import \"sakka.typ\": youtube",
                }
            }
        })
        .to_string();
        let result = maybe_inject_sakka(msg.as_bytes());
        assert!(result.is_some(), "should produce injection frame");
        let frame = result.unwrap();
        let header_end = find_header_end(&frame).unwrap();
        let _len = parse_content_length(&frame[..header_end]).unwrap();
        let body: serde_json::Value =
            serde_json::from_slice(&frame[header_end..]).unwrap();
        assert_eq!(body["method"].as_str().unwrap(), "textDocument/didOpen");
        assert_eq!(
            body["params"]["textDocument"]["uri"].as_str().unwrap(),
            "file:///D:/site/blog/posts/general/sakka.typ"
        );
        assert!(body["params"]["textDocument"]["text"]
            .as_str()
            .unwrap()
            .contains("youtube"));
    }

    #[test]
    fn test_maybe_inject_sakka_skips_other_methods() {
        let msg = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {}
        })
        .to_string();
        assert!(maybe_inject_sakka(msg.as_bytes()).is_none());
    }

    #[test]
    fn test_lsp_frame_roundtrip() {
        let body = br#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#;
        let frame = lsp_frame(body);
        // Frame must start with Content-Length header
        let header_end = find_header_end(&frame).unwrap();
        let len = parse_content_length(&frame[..header_end]).unwrap();
        assert_eq!(len, body.len());
        assert_eq!(&frame[header_end..], body);
    }
}
