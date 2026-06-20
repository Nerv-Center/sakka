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

/// An issued LSP ticket: bound to one space at issuance time so the WebSocket
/// handler can scope tinymist's root to that space's content dir.
#[derive(Clone)]
pub struct LspTicket {
    pub expiry: std::time::Instant,
    pub space: String,
}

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
    // WebSocket connections cannot carry the Authorization header, so the
    // token is passed as `?token=`. We accept only credentials that have
    // already been gated for LSP access:
    //
    //   1. an LSP ticket from POST /api/auth/lsp-ticket — issued only to users
    //      with a per-space write role; scoped to that specific space.
    //   2. the global API token (operator-level credential used by
    //      CLI / scripts), which grants project-wide access.
    //
    // Raw user session tokens are NOT accepted here. Honoring them bypasses
    // the editor/admin gate enforced by `lsp-ticket` and lets any logged-in
    // viewer drive tinymist over `project_dir` (read+write).
    //
    // Resolve the credential's scope. Dev mode (no api_token_hash) keeps the
    // project-wide root, matching auth_middleware.
    let scope = if state.api_token_hash.is_some() {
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
        match authenticate_lsp_token(&state, token).await {
            Some(a) => a,
            None => {
                return (
                    StatusCode::UNAUTHORIZED,
                    serde_json::json!({ "error": "invalid or missing token" }).to_string(),
                )
                    .into_response();
            }
        }
    } else {
        LspAuth::Operator
    };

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

    let tinymist_path = resolve_tinymist().map(|(p, _)| p);
    let Some(tinymist_path) = tinymist_path else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            serde_json::json!({
                "error": "tinymist binary not found; install it on the server's PATH or set the SAKKA_TINYMIST_PATH env var"
            })
            .to_string(),
        )
            .into_response();
    };

    let root = match &scope {
        LspAuth::Space(slug) => state.project_dir.join("content").join(slug),
        LspAuth::Operator => state.project_dir.clone(),
    };
    // The space slug was validate_slug'd at ticket issuance, so it cannot escape
    // `content/`. Canonicalize for the proxy's containment checks; refuse if the
    // space has no content dir yet (LSP needs a real working directory).
    let root = match root.canonicalize() {
        Ok(p) => p,
        Err(_) => {
            let err_msg = match &scope {
                LspAuth::Space(_) => "space has no content directory yet",
                LspAuth::Operator => "project directory does not exist",
            };
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                serde_json::json!({ "error": err_msg }).to_string(),
            )
                .into_response();
        }
    };
    ws.on_upgrade(move |socket| async move {
        // `permit` is held here and dropped when the connection ends,
        // releasing the slot for the next caller.
        let _permit = permit;
        proxy_lsp(socket, tinymist_path, root).await;
    })
}

/// What a redeemed LSP credential authorizes.
#[derive(Debug, Clone)]
pub(crate) enum LspAuth {
    /// A per-space ticket: tinymist root is scoped to this space's content dir.
    Space(String),
    /// The operator API token (CLI/scripts): project-wide root.
    Operator,
}

/// Validate an LSP WebSocket credential and return what it authorizes.
///
/// Accepts: (a) an unexpired single-use LSP ticket from `/api/auth/lsp-ticket`,
/// which binds to a specific space and is issued only to users with a
/// per-space write role (or instance admins); (b) the global API token
/// (operator credential for CLI/scripts), which grants project-wide access.
///
/// Plain user session tokens are intentionally rejected — see the
/// comment in [`lsp_ws_handler`].
pub(crate) async fn authenticate_lsp_token(state: &AppState, token: &str) -> Option<LspAuth> {
    let hash = crate::api::auth::sha256_hex(token);
    {
        let mut tickets = state.lsp_tickets.lock().await;
        let now = std::time::Instant::now();
        if let Some(ticket) = tickets.get(&hash).cloned() {
            tickets.remove(&hash); // single-use: always discard
            if ticket.expiry > now {
                return Some(LspAuth::Space(ticket.space));
            }
        }
    }
    if let Some(hash_pw) = state.api_token_hash.as_deref() {
        let hash_pw = hash_pw.to_owned();
        let token = token.to_owned();
        let ok = tokio::task::spawn_blocking(move || super::auth::verify_password(&token, &hash_pw))
            .await
            .unwrap_or(false);
        if ok { return Some(LspAuth::Operator); }
    }
    None
}

/// Resolve which tinymist binary to spawn.
///
/// Source of truth, in order:
///   1. `SAKKA_TINYMIST_PATH` environment variable — operator-controlled,
///      set at process launch. NOT read from `sakka.toml` because the
///      project directory is writable by the runtime user, which would let
///      anyone with write access to `sakka.toml` (or the LSP write
///      primitive) point spawning at `/bin/sh` and get code execution.
///   2. `tinymist` (or `tinymist.exe`) on `PATH`, skipping any relative
///      `PATH` entries to avoid current-directory hijacks.
fn resolve_tinymist() -> Option<(PathBuf, &'static str)> {
    if let Some(raw) = std::env::var_os("SAKKA_TINYMIST_PATH") {
        let p = PathBuf::from(raw);
        return if p.is_file() { Some((p, "env")) } else { None };
    }
    which_tinymist().map(|p| (p, "path"))
}

/// `GET /api/lsp/status` — auth-required diagnostic endpoint.
///
/// Reports whether the LSP is enabled in config and whether the tinymist
/// binary is actually resolvable, so an admin can see from the settings UI
/// without dropping to a terminal. `source` is `"env"` if discovered via
/// `SAKKA_TINYMIST_PATH`, `"path"` if discovered via the PATH lookup, or
/// `null` if not detected.
pub async fn lsp_status(
    State(state): State<Arc<AppState>>,
) -> axum::Json<serde_json::Value> {
    let enabled = SiteConfig::load(&state.project_dir)
        .map(|c| c.editor.tinymist_lsp)
        .unwrap_or(true);
    let (path, source) = match resolve_tinymist() {
        Some((p, src)) => (Some(p.to_string_lossy().into_owned()), Some(src)),
        None => (None, None),
    };
    axum::Json(serde_json::json!({
        "enabled": enabled,
        "path":    path,
        "source":  source,
    }))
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
                        if let Ok(text) = String::from_utf8(frame)
                            && tx.send(text).is_err() { return; }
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
                        if !sakka_injected
                            && let Some(inject) = maybe_inject_sakka(t.as_bytes()) {
                                if stdin.write_all(&inject).await.is_err() { break; }
                                sakka_injected = true;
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
    use std::sync::Arc;
    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<crate::serve::AppState> {
        let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
        Arc::new(crate::serve::test_app_state(tmp, pool).await)
    }

    #[tokio::test]
    async fn redeeming_a_ticket_returns_its_bound_space() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let raw = "rawtoken123";
        let hash = crate::api::auth::sha256_hex(raw);
        state.lsp_tickets.lock().await.insert(
            hash,
            LspTicket { expiry: std::time::Instant::now() + std::time::Duration::from_secs(60), space: "alpha".into() },
        );
        match authenticate_lsp_token(&state, raw).await {
            Some(LspAuth::Space(s)) => assert_eq!(s, "alpha"),
            other => panic!("expected Space(alpha), got {:?}", other.map(|_| ())),
        }
        // single-use: gone after redemption
        assert!(state.lsp_tickets.lock().await.is_empty());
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
            assert!(p.is_absolute(), "which_tinymist must only return absolute paths");
        }
    }
}
