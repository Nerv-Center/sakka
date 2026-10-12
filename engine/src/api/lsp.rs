use std::collections::{HashMap, HashSet};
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
        proxy_lsp(socket, tinymist_path, root, state.project_dir.clone()).await;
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

/// Where the resolved tinymist binary came from.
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

async fn proxy_lsp(mut socket: WebSocket, tinymist: PathBuf, root: PathBuf, project_dir: PathBuf) {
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
    let modules = tokio::task::spawn_blocking(move || load_lsp_modules(&project_dir))
        .await.unwrap_or_default();
    let mut injected_dirs = HashSet::new();
    let mut injected_buffers = HashSet::new();
    loop {
        tokio::select! {
            // Direction A: WebSocket → tinymist stdin (add Content-Length framing)
            msg = socket.recv() => {
                match msg {
                    Some(Ok(Message::Text(t))) => {
                        if t.len() > MAX_LSP_MSG_BYTES { break; }
                        let bytes = t.as_bytes();
                        match classify_editor_message(bytes, &root, &injected_buffers) {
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
                                if let Some(dir) = opened_document_dir(bytes)
                                    && injected_dirs.insert(dir)
                                    && let Some((inject, paths)) = maybe_inject_libraries(bytes, &modules) {
                                        injected_buffers.extend(paths);
                                        if stdin.write_all(&inject).await.is_err() { break; }
                                    }
                                let framed = lsp_frame(bytes);
                                if stdin.write_all(&framed).await.is_err() { break; }
                            }
                        }
                    }
                    Some(Ok(Message::Binary(b))) => {
                        if b.len() > MAX_LSP_MSG_BYTES { break; }
                        match classify_editor_message(&b, &root, &injected_buffers) {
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
                                if let Some(dir) = opened_document_dir(&b)
                                    && injected_dirs.insert(dir)
                                    && let Some((inject, paths)) = maybe_inject_libraries(&b, &modules) {
                                        injected_buffers.extend(paths);
                                        if stdin.write_all(&inject).await.is_err() { break; }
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

/// Load the same top-level library modules used by compilation, with a
/// bounded read budget. Only virtual buffers are exposed; the root stays scoped.
fn load_lsp_modules(project: &Path) -> Vec<(String, String)> {
    use std::io::Read;
    let Ok(lib) = project.join("lib").canonicalize() else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(&lib) else { return Vec::new() };
    let mut modules = Vec::new();
    let mut remaining = MAX_LSP_MSG_BYTES;
    for entry in entries.flatten().take(256) {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("typ") { continue; }
        let Ok(resolved) = path.canonicalize() else { continue };
        if !resolved.starts_with(&lib) { continue; }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else { continue };
        if name == "sakka.typ" { continue; }
        let Ok(file) = std::fs::File::open(&resolved) else { continue };
        let mut content = String::new();
        if file.take(remaining as u64 + 1).read_to_string(&mut content).is_err()
            || content.len() > remaining { continue; }
        remaining -= content.len();
        modules.push((name.to_owned(), content));
    }
    modules.sort_by(|a, b| a.0.cmp(&b.0));
    modules
}

fn opened_document_dir(json: &[u8]) -> Option<String> {
    if inbound_method(json)?.as_str() != "textDocument/didOpen" { return None; }
    let uri = inbound_doc_uri(json)?;
    Some(uri[..uri.rfind('/')?].to_owned())
}

fn maybe_inject_libraries(json: &[u8], modules: &[(String, String)]) -> Option<(Vec<u8>, std::collections::HashSet<PathBuf>)> {
    let dir = opened_document_dir(json)?;
    let active_path = file_uri_to_path(&inbound_doc_uri(json)?)?;
    let mut frames = Vec::new();
    let mut paths = std::collections::HashSet::new();
    let builtin = ("sakka.typ".to_owned(), SAKKA_HELPERS_LSP.to_owned());
    for (name, content) in std::iter::once(&builtin).chain(modules.iter().filter(|(name, _)| name != "sakka.typ")) {
        if name.contains(['/', '\\']) || !name.ends_with(".typ") { continue; }
        let encoded: String = name.bytes().map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() }
            else { format!("%{b:02X}") }
        }).collect();
        let uri = format!("{dir}/{encoded}");
        let Some(path) = file_uri_to_path(&uri) else { continue };
        // A real post may have the same name as a helper. Its buffer wins.
        if normalize_lexically(&path) == normalize_lexically(&active_path) { continue; }
        paths.insert(normalize_lexically(&path));
        let notification = serde_json::json!({
            "jsonrpc": "2.0", "method": "textDocument/didOpen",
            "params": { "textDocument": {
                "uri": uri, "languageId": "typst",
                "version": 1, "text": content,
            } }
        });
        frames.extend(lsp_frame(notification.to_string().as_bytes()));
    }
    Some((frames, paths))
}

/// Only buffers actually injected by the server are read-only.
fn classify_editor_message(msg: &[u8], root: &Path, injected: &std::collections::HashSet<PathBuf>) -> InboundAction {
    if let Some(method) = inbound_method(msg)
        && matches!(method.as_str(), "textDocument/didOpen" | "textDocument/didChange" | "textDocument/didSave" | "textDocument/didClose")
        && let Some(uri) = inbound_doc_uri(msg)
        && let Some(path) = file_uri_to_path(&uri)
        && injected.contains(&normalize_lexically(&path)) {
            return InboundAction::Drop;
        }
    classify_inbound(msg, root)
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
    // Percent-decoding happens before this check. Collapsing parent segments
    // first can hide a symlink escape from the containment comparison.
    if path.components().any(|part| matches!(part, Component::ParentDir)) {
        return false;
    }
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
mod tests;
