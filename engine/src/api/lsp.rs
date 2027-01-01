//! Authenticates language-server sessions and validates editor document paths.
//! Native execution and transport limits are owned by the confined session.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use axum::Extension;
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};

use serde::Serialize;

use crate::api::auth_quota::{AttemptBudget, Refusal};
use crate::api::instance_token;
use crate::api::network_boundary::{open_without_credential, sent_by_this_machine};
use crate::serve::AppState;
mod framing;
#[cfg(test)]
mod isolation_tests;
mod messages;
mod session;
mod transport;
mod workspace;
use session::proxy_lsp;

/// An issued LSP ticket: bound to its user and one space so redemption can
/// recheck current access before tinymist opens that space's content dir.
#[derive(Clone)]
pub struct LspTicket {
    pub expiry: std::time::Instant,
    pub user_id: i64,
    pub space: String,
    pub credential_hash: String,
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
    crate::api::RequestOrigin(origin): crate::api::RequestOrigin,
    Extension(attempts): Extension<AttemptBudget>,
    headers: HeaderMap,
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
    // project-wide root for local requests, matching the API's authentication.
    // Browsers let a page open a WebSocket to any server and read from it, so
    // the page has to be local too.
    let open = open_without_credential(&state, &headers) && sent_by_this_machine(&headers);
    let scope = if !open {
        let Some(token) = params.get("token").map(String::as_str) else {
            return (
                StatusCode::UNAUTHORIZED,
                serde_json::json!({ "error": "missing token" }).to_string(),
            )
                .into_response();
        };
        match authenticate_lsp_token(&state, origin, attempts, token).await {
            Err(refusal) => return refusal.into_response(),
            Ok(Some(a)) => a,
            Ok(None) => {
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
    let Ok(permit) = state.lsp_semaphore.clone().try_acquire_owned() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            serde_json::json!({ "error": "too many concurrent LSP connections" }).to_string(),
        )
            .into_response();
    };

    let Ok(config) = crate::site_config::load(&state.project_dir).await else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            serde_json::json!({ "error": "failed to load config" }).to_string(),
        )
            .into_response();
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
        LspAuth::Space { slug, .. } => state.project_dir.join("content").join(slug),
        LspAuth::Operator => state.project_dir.clone(),
    };
    // The space slug was validate_slug'd at ticket issuance, so it cannot escape
    // `content/`. Canonicalize for the proxy's containment checks; refuse if the
    // space has no content dir yet (LSP needs a real working directory).
    let Ok(root) = root.canonicalize() else {
        let err_msg = match &scope {
            LspAuth::Space { .. } => "space has no content directory yet",
            LspAuth::Operator => "project directory does not exist",
        };
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            serde_json::json!({ "error": err_msg }).to_string(),
        )
            .into_response();
    };
    ws.max_message_size(MAX_LSP_MSG_BYTES)
        .max_frame_size(MAX_LSP_MSG_BYTES)
        .on_upgrade(move |socket| async move {
            proxy_lsp(
                socket,
                tinymist_path,
                root,
                state.project_dir.clone(),
                scope,
                state.pool.clone(),
                permit,
            )
            .await;
        })
}

/// What a redeemed LSP credential authorizes.
#[derive(Debug, Clone)]
pub(crate) enum LspAuth {
    /// A per-space ticket: tinymist root is scoped to this space's content dir.
    Space {
        user_id: i64,
        slug: String,
        credential_hash: String,
        /// Where the WebSocket connection comes from, for the network policy.
        origin: sakka_db::admission::Origin,
    },
    /// The operator API token (CLI/scripts): project-wide root.
    Operator,
}

impl LspAuth {
    /// Fail closed when the issuing credential, its network policy or the
    /// space write permission no longer allows the session.
    async fn currently_allowed(&self, pool: &sakka_db::Pool) -> bool {
        let Self::Space {
            user_id,
            slug,
            credential_hash,
            origin,
        } = self
        else {
            return true;
        };
        let presented = sakka_db::admission::Presented::BoundTo {
            user_id: *user_id,
            credential_hash,
        };
        if !matches!(
            sakka_db::admission::access(pool, *origin, presented).await,
            Ok(sakka_db::admission::Access::Granted(_))
        ) {
            return false;
        }
        matches!(
            sakka_db::permissions::has_write_role_in_space(pool, *user_id, slug).await,
            Ok(true)
        )
    }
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
///
/// A credential that is no ticket spends one of the address's `attempts` at
/// the instance token.
pub(super) async fn authenticate_lsp_token(
    state: &AppState,
    origin: sakka_db::admission::Origin,
    attempts: AttemptBudget,
    token: &str,
) -> Result<Option<LspAuth>, Refusal> {
    let hash = crate::api::auth::sha256_hex(token);
    let ticket = {
        let mut tickets = state.lsp_tickets.lock().await;
        tickets.remove(&hash) // single-use, including denied or expired tickets
    };
    if let Some(ticket) = ticket {
        if ticket.expiry <= std::time::Instant::now() {
            return Ok(None);
        }
        let scope = LspAuth::Space {
            user_id: ticket.user_id,
            slug: ticket.space,
            credential_hash: ticket.credential_hash,
            origin,
        };
        return Ok(scope.currently_allowed(&state.pool).await.then_some(scope));
    }
    let ip = origin.client().unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    let operator = instance_token::verify(state, attempts, ip, token).await?
        && matches!(
            sakka_db::admission::access(
                &state.pool,
                origin,
                sakka_db::admission::Presented::Instance
            )
            .await,
            Ok(sakka_db::admission::Access::Granted(_))
        );
    Ok(operator.then_some(LspAuth::Operator))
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
    pub path: Option<String>,
    pub source: Option<LspBinarySource>,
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
pub(crate) fn resolve_tinymist() -> Option<(PathBuf, LspBinarySource)> {
    if let Some(raw) = std::env::var_os("SAKKA_TINYMIST_PATH") {
        let p = PathBuf::from(raw);
        return if p.is_absolute() && p.is_file() {
            Some((p, LspBinarySource::Env))
        } else {
            None
        };
    }
    which_tinymist().map(|p| (p, LspBinarySource::Path))
}

/// `GET /api/lsp/status` — admin-only diagnostic endpoint.
///
/// Reports whether the LSP is enabled in config and whether the tinymist
/// binary is actually resolvable, so an admin can see from the settings UI
/// without dropping to a terminal. `source` is `"env"` if discovered via
/// `SAKKA_TINYMIST_PATH`, `"path"` if discovered via the PATH lookup, or
/// `null` if not detected.
pub async fn lsp_status(State(state): State<Arc<AppState>>) -> axum::Json<LspStatus> {
    let enabled = crate::site_config::load(&state.project_dir)
        .await
        .map(|c| c.editor.tinymist_lsp)
        .unwrap_or(true);
    let (path, source) = match resolve_tinymist() {
        Some((p, src)) => (Some(p.to_string_lossy().into_owned()), Some(src)),
        None => (None, None),
    };
    axum::Json(LspStatus {
        enabled,
        path,
        source,
    })
}

fn which_tinymist() -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|paths| which_tinymist_in(&paths))
}

fn which_tinymist_in(paths: &std::ffi::OsStr) -> Option<PathBuf> {
    let names = if cfg!(windows) {
        ["tinymist-sakka.exe", "tinymist.exe"]
    } else {
        ["tinymist-sakka", "tinymist"]
    };
    names.into_iter().find_map(|name| {
        std::env::split_paths(paths).find_map(|dir| {
            // Skip relative PATH entries (e.g. ".", "") to prevent executing
            // an attacker-placed binary from the current working directory.
            if !dir.is_absolute() {
                return None;
            }
            let candidate = dir.join(name);
            if candidate.is_file() {
                Some(candidate)
            } else {
                None
            }
        })
    })
}

/// Wrap a raw JSON payload in LSP Content-Length framing for stdin.
fn lsp_frame(body: &[u8]) -> Vec<u8> {
    let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(body);
    out
}

/// Find the byte position after the `\r\n\r\n` header terminator.
fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4)
}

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
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(b);
            i += 3;
            continue;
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
            Component::ParentDir => {
                out.pop();
            }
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
    let Some(path) = file_uri_to_path(doc_uri) else {
        return false;
    };
    // Percent-decoding happens before this check. Collapsing parent segments
    // first can hide a symlink escape from the containment comparison.
    if path
        .components()
        .any(|part| matches!(part, Component::ParentDir))
    {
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
/// is replaced with server-owned HTML settings without automatic file export.
///
/// Client `initializationOptions.typstExtraArgs: ["--root", …]` can override
/// `rootUri` and re-open the whole project root, so stripping
/// client `initializationOptions` is required, not optional. The client's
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
        params.insert(
            "rootUri".into(),
            serde_json::Value::String(root_uri.clone()),
        );
        params.insert(
            "rootPath".into(),
            serde_json::Value::String(root.to_string_lossy().into_owned()),
        );
        params.insert(
            "workspaceFolders".into(),
            serde_json::json!([{ "uri": root_uri, "name": "space" }]),
        );
        // Client-supplied initializationOptions can carry typstExtraArgs with
        // an arbitrary --root, overriding rootUri. Replace the whole field
        // with server-owned settings. Sakka compiles HTML, so paged-mode
        // diagnostics would incorrectly reject valid html.elem calls.
        params.insert(
            "initializationOptions".into(),
            serde_json::json!({
                "exportTarget": "html", "exportPdf": "never"
            }),
        );
    }
    Some(lsp_frame(v.to_string().as_bytes()))
}

#[cfg(test)]
mod tests;
