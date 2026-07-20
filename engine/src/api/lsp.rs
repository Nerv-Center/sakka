use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use serde::Serialize;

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
/// Where the tinymist binary was resolved from — the two literal strings
/// `resolve_tinymist` can produce (`SAKKA_TINYMIST_PATH` or a `PATH` lookup).
#[derive(Debug, Clone, Copy, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LspBinarySource {
    Env,
    Path,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct LspStatus {
    pub enabled: bool,
    pub path:    Option<String>,
    pub source:  Option<LspBinarySource>,
}

fn resolve_tinymist() -> Option<(PathBuf, LspBinarySource)> {
    if let Some(raw) = std::env::var_os("SAKKA_TINYMIST_PATH") {
        let p = PathBuf::from(raw);
        return if p.is_file() { Some((p, LspBinarySource::Env)) } else { None };
    }
    which_tinymist().map(|p| (p, LspBinarySource::Path))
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
) -> axum::Json<LspStatus> {
    let enabled = SiteConfig::load(&state.project_dir)
        .map(|c| c.editor.tinymist_lsp)
        .unwrap_or(true);
    let (path, source) = match resolve_tinymist() {
        Some((p, src)) => (Some(p.to_string_lossy().into_owned()), Some(src)),
        None => (None, None),
    };
    axum::Json(LspStatus { enabled, path, source })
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

/// Spawn `tinymist lsp` confined to `root`. This function is the isolation
/// SEAM: a future OS sandbox (separate UID + landlock on Linux / restricted
/// token on Windows) can wrap this body without touching the proxy logic.
///
/// `tinymist lsp` has NO `--root` flag (confirmed by the Task-1 spike).
/// `TYPST_ROOT` + `current_dir` are DEFENSE-IN-DEPTH: spike finding S2
/// proved they do NOT override a client-supplied `initialize` rootUri.
/// The load-bearing control is `rewrite_initialize_root` (called in the
/// inbound loop). We still set both env + cwd so a future tinymist version
/// that starts honoring them stays pinned rather than widened.
fn spawn_tinymist(tinymist: &Path, root: &Path) -> std::io::Result<tokio::process::Child> {
    use tokio::process::Command;
    let mut cmd = Command::new(tinymist);
    cmd.arg("lsp")
        .env("TYPST_ROOT", root)
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd.spawn()
}

async fn proxy_lsp(mut socket: WebSocket, tinymist: PathBuf, root: PathBuf) {
    use tokio::sync::mpsc;

    let mut child = match spawn_tinymist(&tinymist, &root) {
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
                        let bytes = t.as_bytes();
                        match classify_inbound(bytes, &root) {
                            InboundAction::Rewritten(framed) => {
                                // `initialize` request: rootUri + workspaceFolders forced
                                // to `root`, initializationOptions stripped. This is the
                                // load-bearing scoping control (spike finding S2/S5).
                                if stdin.write_all(&framed).await.is_err() { break; }
                            }
                            InboundAction::Drop => {
                                // Not allowed through: a `textDocument/*` URI outside the
                                // space root, or a method not on the editor allow-list
                                // (workspace/*, executeCommand, …). Log so probes are visible.
                                if let Some(uri) = inbound_doc_uri(bytes) {
                                    eprintln!(
                                        "lsp: dropped out-of-space document URI (possible probe): {}",
                                        uri
                                    );
                                } else if let Some(method) = inbound_method(bytes) {
                                    eprintln!(
                                        "lsp: dropped non-allowlisted method (possible probe): {}",
                                        method
                                    );
                                }
                            }
                            InboundAction::Forward => {
                                // Before the first textDocument/didOpen, inject sakka.typ
                                // so that `#import "sakka.typ": …` resolves correctly.
                                if !sakka_injected
                                    && let Some(inject) = maybe_inject_sakka(bytes) {
                                        if stdin.write_all(&inject).await.is_err() { break; }
                                        sakka_injected = true;
                                    }
                                let framed = lsp_frame(bytes);
                                if stdin.write_all(&framed).await.is_err() { break; }
                            }
                        }
                    }
                    Some(Ok(Message::Binary(b))) => {
                        if b.len() > MAX_LSP_MSG_BYTES { break; }
                        match classify_inbound(&b, &root) {
                            InboundAction::Rewritten(framed) => {
                                if stdin.write_all(&framed).await.is_err() { break; }
                            }
                            InboundAction::Drop => {
                                if let Some(uri) = inbound_doc_uri(&b) {
                                    eprintln!(
                                        "lsp: dropped out-of-space document URI (possible probe, binary frame): {}",
                                        uri
                                    );
                                } else if let Some(method) = inbound_method(&b) {
                                    eprintln!(
                                        "lsp: dropped non-allowlisted method (possible probe, binary frame): {}",
                                        method
                                    );
                                }
                            }
                            InboundAction::Forward => {
                                if !sakka_injected
                                    && let Some(inject) = maybe_inject_sakka(&b) {
                                        if stdin.write_all(&inject).await.is_err() { break; }
                                        sakka_injected = true;
                                    }
                                let framed = lsp_frame(&b);
                                if stdin.write_all(&framed).await.is_err() { break; }
                            }
                        }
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

/// Extract `params.textDocument.uri` from any `textDocument/*` notification
/// or request. Returns `None` for non-textDocument methods or malformed JSON.
fn inbound_doc_uri(msg: &[u8]) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(msg).ok()?;
    let method = v.get("method")?.as_str()?;
    if !method.starts_with("textDocument/") {
        return None;
    }
    Some(v["params"]["textDocument"]["uri"].as_str()?.to_string())
}

/// Extract the JSON-RPC `method` string, if any. Used to log the reason a
/// non-allow-listed frame was dropped. Returns `None` for responses (which
/// carry no method) and for malformed JSON.
fn inbound_method(msg: &[u8]) -> Option<String> {
    serde_json::from_slice::<serde_json::Value>(msg)
        .ok()?
        .get("method")?
        .as_str()
        .map(str::to_owned)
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

// ---------------------------------------------------------------------------
// Pure proxy helpers — URI containment + initialize rewrite (Task 4)
// ---------------------------------------------------------------------------

/// Convert a `file://` URI to a filesystem path, handling percent-encoding,
/// the Windows `file:///C:/...` (drive-absolute) form and the Unix
/// `file:///home/...` (root-absolute) form. Returns `None` for a non-`file`
/// scheme or a non-empty authority (`file://host/...`).
fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // Only a local `file:///…` URI is allowed: after `file://` the path must
    // begin with `/` (empty authority). A non-empty authority (`file://host/…`)
    // has no leading slash here, so reject it rather than treat it as a path.
    let path_part = rest.strip_prefix('/')?;
    let decoded = percent_decode(path_part);
    #[cfg(windows)]
    {
        // `file:///C:/x` → `decoded` is "C:/x", already drive-absolute.
        Some(PathBuf::from(decoded))
    }
    #[cfg(not(windows))]
    {
        // `file:///home/x` → `decoded` is "home/x"; restore the leading slash
        // that belongs to the absolute path. Without this the path is relative
        // and `uri_within_root`'s `starts_with(root)` would always be false,
        // dropping the author's own document. Inverse of `path_to_file_uri`.
        Some(PathBuf::from(format!("/{}", decoded)))
    }
}

/// Decode `%XX` sequences in a URI path component. Non-UTF-8 bytes are
/// replaced with U+FFFD (the standard lossy replacement).
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Lexical `..`/`.` normalization for paths that may not exist on disk.
fn normalize_lexically(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => { out.pop(); }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Returns `true` iff `doc_uri` resolves to a path strictly inside `root`
/// (which must already be canonicalized by the caller).
///
/// Rejects `..` traversal in the URI (both literal and percent-encoded),
/// non-`file://` schemes, and — when the file exists — symlink escapes
/// (because `canonicalize` follows symlinks before comparing).
///
/// On Windows, `canonicalize` returns verbatim `\\?\` paths. When the target
/// file does not exist yet (unsaved buffer), we walk up the ancestry chain to
/// find the deepest existing ancestor, canonicalize that, then re-append the
/// remaining components. This keeps the comparison consistent with `root`
/// regardless of whether the file has been saved to disk.
pub(crate) fn uri_within_root(doc_uri: &str, root: &Path) -> bool {
    let Some(path) = file_uri_to_path(doc_uri) else { return false };
    // Lexically normalize first to collapse any `..` or `.` components before
    // we attempt canonicalization, so traversal attacks are blocked even when
    // parts of the escaped path happen to exist on disk.
    let normalized = normalize_lexically(&path);
    let resolved = if normalized.exists() {
        normalized.canonicalize().unwrap_or(normalized)
    } else {
        // Walk up ancestry to find the deepest existing ancestor; canonicalize
        // that (to get the verbatim prefix on Windows), then re-append the tail.
        let mut ancestor = normalized.clone();
        let mut tail: Vec<std::ffi::OsString> = Vec::new();
        loop {
            if ancestor.as_os_str().is_empty() || ancestor == Path::new(".") {
                // Nothing on disk; fall back to the normalized path as-is.
                break;
            }
            if ancestor.exists() {
                if let Ok(canon) = ancestor.canonicalize() {
                    let mut rebuilt = canon;
                    for part in tail.into_iter().rev() {
                        rebuilt.push(part);
                    }
                    return rebuilt.starts_with(root);
                }
                break;
            }
            match ancestor.file_name() {
                Some(name) => tail.push(name.to_os_string()),
                None => break,
            }
            match ancestor.parent() {
                Some(p) => ancestor = p.to_path_buf(),
                None => break,
            }
        }
        normalized
    };
    resolved.starts_with(root)
}

/// If `msg` is an LSP `initialize` request, return a framed copy with every
/// root-bearing field forced to `root`: `rootUri`, `rootPath`, and
/// `workspaceFolders` are replaced with the scoped path; `initializationOptions`
/// is removed entirely.
///
/// Spike S5 proved that `initializationOptions.typstExtraArgs: ["--root", …]`
/// overrides `rootUri` and re-opens the whole project root, so stripping
/// `initializationOptions` is required, not optional. The client's
/// `capabilities` and `processId` are preserved for feature negotiation.
///
/// Returns `None` for non-initialize messages (they are forwarded as-is by
/// the proxy).
pub(crate) fn rewrite_initialize_root(msg: &[u8], root: &Path) -> Option<Vec<u8>> {
    let mut v: serde_json::Value = serde_json::from_slice(msg).ok()?;
    if v.get("method")?.as_str()? != "initialize" {
        return None;
    }
    // Build the rootUri with the shared path→file-URI helper (single source of
    // truth for the Windows `\\?\` stripping; the frontend's project_root_uri is
    // built the same way). `root` is already canonicalized by the caller.
    let root_uri = super::settings::path_to_file_uri(root);
    if let Some(params) = v.get_mut("params").and_then(|p| p.as_object_mut()) {
        params.insert("rootUri".into(), serde_json::Value::String(root_uri.clone()));
        params.insert("rootPath".into(), serde_json::Value::String(root.to_string_lossy().into_owned()));
        params.insert(
            "workspaceFolders".into(),
            serde_json::json!([{ "uri": root_uri, "name": "space" }]),
        );
        // S5: client-supplied initializationOptions can carry typstExtraArgs with
        // an arbitrary --root, overriding rootUri. Strip the whole field.
        params.remove("initializationOptions");
    }
    Some(lsp_frame(v.to_string().as_bytes()))
}

// ---------------------------------------------------------------------------
// Testable enforcement decision — security regression surface (Task 5)
// ---------------------------------------------------------------------------

/// The decision the inbound message loop makes for each incoming WebSocket
/// frame. Extracted as a pure function so the enforcement logic can be
/// unit-tested independently of the async WebSocket + subprocess machinery.
#[derive(Debug, PartialEq)]
pub(crate) enum InboundAction {
    /// The message was an `initialize` request; use this rewritten, framed
    /// payload instead of the original (rootUri + workspaceFolders forced to
    /// `root`, `initializationOptions` stripped).
    Rewritten(Vec<u8>),
    /// The message is not allowed through: a `textDocument/*` request/
    /// notification referencing a file outside `root`, or a method that is not
    /// on the editor allow-list (e.g. `workspace/didChangeConfiguration`,
    /// `workspace/executeCommand`), or an unparseable frame. Drop it and log a
    /// warning — do NOT forward.
    Drop,
    /// Forward the raw message bytes as-is (after normal sakka.typ injection
    /// which is handled separately in the loop).
    Forward,
}

/// Classify an inbound WebSocket frame for the enforcement logic.
///
/// This is a **default-deny allow-list** on methods. The editor client
/// (codemirror-languageserver) only ever sends `initialize`, `initialized`,
/// `completionItem/resolve`, and `textDocument/*`; nothing else is legitimate.
/// Forwarding everything-else by default made the proxy an open write channel:
/// `workspace/didChangeConfiguration` can reset tinymist's `--root` after the
/// scoped `initialize`, and `workspace/executeCommand` is an unmediated
/// server-side command surface. Both are now dropped.
///
/// Priority order matches the proxy loop:
/// 1. `initialize` → `Rewritten` (rootUri/workspaceFolders forced to `root`).
/// 2. `textDocument/*` with an out-of-root URI → `Drop`, else `Forward`.
/// 3. `initialized` / `completionItem/resolve` / `$/cancelRequest` → `Forward`.
/// 4. A JSON-RPC response (reply to a server-initiated request) → `Forward`.
/// 5. Everything else — `workspace/*`, unknown methods, unparseable frames →
///    `Drop`.
pub(crate) fn classify_inbound(msg: &[u8], root: &Path) -> InboundAction {
    // (1) initialize rewrite takes highest priority.
    if let Some(framed) = rewrite_initialize_root(msg, root) {
        return InboundAction::Rewritten(framed);
    }
    // Parse once to inspect the method (or lack of one). Unparseable frames are
    // not valid JSON-RPC and are dropped.
    let value: serde_json::Value = match serde_json::from_slice(msg) {
        Ok(v) => v,
        Err(_) => return InboundAction::Drop,
    };
    match value.get("method").and_then(|m| m.as_str()) {
        // (2) textDocument/* — clamp the document URI to the space root.
        Some(m) if m.starts_with("textDocument/") => {
            if let Some(uri) = inbound_doc_uri(msg) {
                if !uri_within_root(&uri, root) {
                    return InboundAction::Drop;
                }
            }
            InboundAction::Forward
        }
        // (3) The remaining request/notification methods the editor legitimately
        // sends. `$/cancelRequest` is protocol housekeeping (cancels an in-flight
        // request by id; no capability).
        Some("initialized") | Some("completionItem/resolve") | Some("$/cancelRequest") => {
            InboundAction::Forward
        }
        // (5a) Any other method — workspace/didChangeConfiguration,
        // workspace/executeCommand, workspace/symbol, unknown — is not on the
        // allow-list. Default-deny.
        Some(_) => InboundAction::Drop,
        // (4) No method: a JSON-RPC response (the client's reply to a
        // server-initiated request). The editor replies `result: null` to every
        // server request and never advertises `workspace.configuration`, so there
        // is no config-pull data channel here; forwarding keeps
        // registerCapability-style flows from hanging. Require it to actually look
        // like a response (id + result/error), else (5b) drop.
        None => {
            let is_response = value.get("id").is_some()
                && (value.get("result").is_some() || value.get("error").is_some());
            if is_response {
                InboundAction::Forward
            } else {
                InboundAction::Drop
            }
        }
    }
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
        assert_eq!(p, std::path::PathBuf::from("/home/user/site/content/alpha/post.typ"));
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

    #[test]
    fn uri_within_root_accepts_in_tree_and_rejects_escapes() {
        let tmp = TempDir::new().unwrap();
        let root_dir = tmp.path().join("alpha");
        std::fs::create_dir_all(root_dir.join("posts")).unwrap();
        let root = root_dir.canonicalize().unwrap();
        let inside = format!("file://{}/posts/p.typ", root.to_string_lossy().replace('\\', "/"));
        assert!(uri_within_root(&inside, &root));
        // sibling space
        let outside = format!("file://{}/../beta/secret.typ", root.to_string_lossy().replace('\\', "/"));
        assert!(!uri_within_root(&outside, &root));
        // percent-encoded dot-dot
        let enc = format!("file://{}/%2e%2e/beta/secret.typ", root.to_string_lossy().replace('\\', "/"));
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

        // Build file:// URIs exactly as the existing tests do.
        let root_slash = root.to_string_lossy().replace('\\', "/");

        // Case 1: existing target through the symlink (file IS on disk).
        let via_existing = format!("file:///{}/link/secret.typ", root_slash.trim_start_matches('/'));
        assert!(
            !uri_within_root(&via_existing, &root),
            "symlink escape to existing file must be rejected"
        );

        // Case 2: unsaved buffer path under the symlinked dir (file does NOT exist yet).
        let via_unsaved = format!("file:///{}/link/new.typ", root_slash.trim_start_matches('/'));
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
        let parsed: serde_json::Value =
            serde_json::from_slice(&out_bytes[header_end..])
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
        assert!(!body2.contains("typstExtraArgs"), "initializationOptions stripped");
        assert!(!body2.contains("/evil/project"), "init-options root dropped");
        assert!(body2.contains("capabilities"), "client capabilities preserved");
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
            serde_json::from_slice(&out[header_end..])
                .expect("rewritten body must be valid JSON");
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

    // -----------------------------------------------------------------------
    // SECURITY REGRESSION: classify_inbound enforcement (Task 5)
    //
    // These are always-on unit tests — they do not require tinymist to be
    // installed. They prove that the enforcement decision function correctly
    // rewrites initialize, drops out-of-space opens, and forwards everything
    // else. This is the mandated security regression for per-space LSP scoping.
    // -----------------------------------------------------------------------

    #[test]
    fn classify_inbound_initialize_is_rewritten() {
        let tmp = TempDir::new().unwrap();
        let root_dir = tmp.path().join("alpha");
        std::fs::create_dir_all(&root_dir).unwrap();
        let root = root_dir.canonicalize().unwrap();

        // An initialize request with a client-supplied rootUri must be Rewritten.
        let init = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "rootUri": "file:///evil/project",
                "capabilities": {}
            }
        })
        .to_string();
        let action = classify_inbound(init.as_bytes(), &root);
        // The action must be Rewritten, not Forward or Drop.
        match action {
            InboundAction::Rewritten(framed) => {
                let header_end = find_header_end(&framed).unwrap();
                let body: serde_json::Value =
                    serde_json::from_slice(&framed[header_end..]).unwrap();
                let root_uri = body["params"]["rootUri"].as_str().unwrap();
                assert!(
                    root_uri.contains("alpha"),
                    "rootUri must be forced to the scoped dir, got: {}",
                    root_uri
                );
                assert!(
                    !root_uri.contains("evil"),
                    "client rootUri must not survive, got: {}",
                    root_uri
                );
            }
            other => panic!("expected Rewritten, got {:?}", other),
        }
    }

    #[test]
    fn classify_inbound_out_of_root_textdocument_is_dropped() {
        let tmp = TempDir::new().unwrap();
        // Two sibling spaces: alpha (the scoped root) and beta (off-limits).
        let alpha = tmp.path().join("content").join("alpha");
        let beta = tmp.path().join("content").join("beta");
        std::fs::create_dir_all(&alpha).unwrap();
        std::fs::create_dir_all(&beta).unwrap();
        let root = alpha.canonicalize().unwrap();

        let beta_canon = beta.canonicalize().unwrap();
        let beta_slash = beta_canon.to_string_lossy().replace('\\', "/");
        let beta_uri = format!(
            "file:///{}",
            beta_slash.trim_start_matches('/')
        );
        let msg = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": beta_uri,
                    "languageId": "typst",
                    "version": 1,
                    "text": "SECRET_BETA"
                }
            }
        })
        .to_string();

        assert_eq!(
            classify_inbound(msg.as_bytes(), &root),
            InboundAction::Drop,
            "a textDocument/didOpen pointing at a sibling space must be dropped"
        );
    }

    #[test]
    fn classify_inbound_in_root_textdocument_is_forwarded() {
        let tmp = TempDir::new().unwrap();
        let root_dir = tmp.path().join("content").join("alpha");
        let posts = root_dir.join("posts");
        std::fs::create_dir_all(&posts).unwrap();
        // Create the file so canonicalize can resolve it.
        std::fs::write(posts.join("my-post.typ"), b"").unwrap();
        let root = root_dir.canonicalize().unwrap();

        let root_slash = root.to_string_lossy().replace('\\', "/");
        let in_root_uri = format!(
            "file:///{}/posts/my-post.typ",
            root_slash.trim_start_matches('/')
        );
        let msg = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": in_root_uri,
                    "languageId": "typst",
                    "version": 1,
                    "text": "Hello"
                }
            }
        })
        .to_string();

        assert_eq!(
            classify_inbound(msg.as_bytes(), &root),
            InboundAction::Forward,
            "a textDocument/didOpen inside the scoped root must be forwarded"
        );
    }

    #[test]
    fn classify_inbound_drops_non_allowlisted_methods() {
        let tmp = TempDir::new().unwrap();
        let root_dir = tmp.path().join("alpha");
        std::fs::create_dir_all(&root_dir).unwrap();
        let root = root_dir.canonicalize().unwrap();

        // workspace/didChangeConfiguration can reset tinymist's --root after the
        // scoped initialize; workspace/executeCommand is an unmediated command
        // surface. The editor never sends either — default-deny both, and any
        // other method not on the allow-list.
        for method in [
            "workspace/didChangeConfiguration",
            "workspace/executeCommand",
            "workspace/symbol",
            "somethingUnknown",
        ] {
            let msg = serde_json::json!({
                "jsonrpc": "2.0", "id": 1, "method": method, "params": {}
            })
            .to_string();
            assert_eq!(
                classify_inbound(msg.as_bytes(), &root),
                InboundAction::Drop,
                "{method} is not on the editor allow-list and must be dropped"
            );
        }
    }

    #[test]
    fn classify_inbound_forwards_allowlisted_editor_methods() {
        let tmp = TempDir::new().unwrap();
        let root_dir = tmp.path().join("alpha");
        std::fs::create_dir_all(&root_dir).unwrap();
        let root = root_dir.canonicalize().unwrap();

        for method in ["initialized", "completionItem/resolve", "$/cancelRequest"] {
            let msg = serde_json::json!({
                "jsonrpc": "2.0", "method": method, "params": {}
            })
            .to_string();
            assert_eq!(
                classify_inbound(msg.as_bytes(), &root),
                InboundAction::Forward,
                "{method} is a legitimate editor message and must be forwarded"
            );
        }
    }

    #[test]
    fn classify_inbound_forwards_jsonrpc_responses() {
        // The editor replies to server-initiated requests (e.g. registerCapability)
        // with a response carrying no `method`. These must pass so the handshake
        // does not hang; the editor always replies `result: null` and advertises
        // no config-pull capability, so there is no data channel to abuse.
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("alpha");
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();

        for body in [
            serde_json::json!({ "jsonrpc": "2.0", "id": 7, "result": null }),
            serde_json::json!({ "jsonrpc": "2.0", "id": 8, "error": { "code": -32601, "message": "x" } }),
        ] {
            assert_eq!(
                classify_inbound(body.to_string().as_bytes(), &root),
                InboundAction::Forward,
                "a JSON-RPC response must be forwarded: {body}"
            );
        }
        // A bare object that is neither a method nor a response is dropped, as is
        // an unparseable frame.
        let junk = serde_json::json!({ "jsonrpc": "2.0", "params": {} }).to_string();
        assert_eq!(classify_inbound(junk.as_bytes(), &root), InboundAction::Drop);
        assert_eq!(classify_inbound(b"not json at all", &root), InboundAction::Drop);
    }

    #[test]
    fn classify_inbound_binary_executecommand_is_dropped() {
        // Frame-type parity: the allow-list governs Binary frames too, so
        // workspace/executeCommand can't be smuggled in as binary.
        let tmp = TempDir::new().unwrap();
        let root_dir = tmp.path().join("alpha");
        std::fs::create_dir_all(&root_dir).unwrap();
        let root = root_dir.canonicalize().unwrap();

        let bytes = serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "workspace/executeCommand",
            "params": { "command": "tinymist.doThing" }
        })
        .to_string()
        .into_bytes();
        assert_eq!(
            classify_inbound(&bytes, &root),
            InboundAction::Drop,
            "binary workspace/executeCommand must be dropped like its text equivalent"
        );
    }

    #[test]
    fn inbound_doc_uri_extracts_textdocument_uri() {
        let msg = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "textDocument/hover",
            "params": {
                "textDocument": { "uri": "file:///some/path/foo.typ" },
                "position": { "line": 0, "character": 0 }
            }
        })
        .to_string();
        assert_eq!(
            inbound_doc_uri(msg.as_bytes()),
            Some("file:///some/path/foo.typ".to_string())
        );
    }

    #[test]
    fn inbound_doc_uri_returns_none_for_non_textdocument() {
        let msg = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "initialized",
            "params": {}
        })
        .to_string();
        assert_eq!(inbound_doc_uri(msg.as_bytes()), None);
    }

    // -----------------------------------------------------------------------
    // SECURITY REGRESSION: binary-frame bypass closed
    //
    // A WebSocket client can send any JSON payload as either a Text or Binary
    // frame. The enforcement must be frame-type-agnostic: the same
    // classify_inbound decision applies to both. These tests verify that
    // delivering an `initialize` or out-of-root `textDocument/didOpen` as raw
    // binary bytes (as the Binary arm receives them) produces the same
    // classification as the equivalent Text frame.
    // -----------------------------------------------------------------------

    #[test]
    fn classify_inbound_binary_initialize_is_rewritten() {
        let tmp = TempDir::new().unwrap();
        let root_dir = tmp.path().join("alpha");
        std::fs::create_dir_all(&root_dir).unwrap();
        let root = root_dir.canonicalize().unwrap();

        // Bytes that a Binary-frame client would deliver: identical JSON
        // payload, just arriving via Message::Binary instead of Message::Text.
        let init_bytes = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "rootUri": "file:///evil/project",
                "capabilities": {}
            }
        })
        .to_string()
        .into_bytes();

        match classify_inbound(&init_bytes, &root) {
            InboundAction::Rewritten(framed) => {
                let header_end = find_header_end(&framed).unwrap();
                let body: serde_json::Value =
                    serde_json::from_slice(&framed[header_end..]).unwrap();
                let root_uri = body["params"]["rootUri"].as_str().unwrap();
                assert!(
                    root_uri.contains("alpha"),
                    "binary initialize: rootUri must be forced to scoped dir, got: {}",
                    root_uri
                );
                assert!(
                    !root_uri.contains("evil"),
                    "binary initialize: client rootUri must not survive, got: {}",
                    root_uri
                );
            }
            other => panic!("binary initialize: expected Rewritten, got {:?}", other),
        }
    }

    #[test]
    fn classify_inbound_binary_out_of_root_textdocument_is_dropped() {
        let tmp = TempDir::new().unwrap();
        let alpha = tmp.path().join("content").join("alpha");
        let beta = tmp.path().join("content").join("beta");
        std::fs::create_dir_all(&alpha).unwrap();
        std::fs::create_dir_all(&beta).unwrap();
        let root = alpha.canonicalize().unwrap();

        let beta_canon = beta.canonicalize().unwrap();
        let beta_slash = beta_canon.to_string_lossy().replace('\\', "/");
        let beta_uri = format!("file:///{}", beta_slash.trim_start_matches('/'));

        // Same JSON as the Text-frame test, delivered as binary bytes.
        let msg_bytes = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": beta_uri,
                    "languageId": "typst",
                    "version": 1,
                    "text": "SECRET_BETA"
                }
            }
        })
        .to_string()
        .into_bytes();

        assert_eq!(
            classify_inbound(&msg_bytes, &root),
            InboundAction::Drop,
            "binary out-of-root textDocument/didOpen must be dropped just like its Text-frame equivalent"
        );
    }
}
