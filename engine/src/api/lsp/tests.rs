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
        assert!(!uri_within_root(&uri, &root), "parent segment must be rejected: {uri}");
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
        assert!(!uri_within_root(&uri, &root), "symlink and parent segment must be rejected: {uri}");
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
    let outside = format!("{}/../beta/secret.typ", crate::api::settings::path_to_file_uri(&root));
    assert!(!uri_within_root(&outside, &root));
    // percent-encoded dot-dot
    let enc = format!("{}/%2e%2e/beta/secret.typ", crate::api::settings::path_to_file_uri(&root));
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

    let beta_uri = crate::api::settings::path_to_file_uri(&beta.join("secret.typ"));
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

    let in_root_uri = crate::api::settings::path_to_file_uri(&posts.join("my-post.typ"));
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

    let beta_uri = crate::api::settings::path_to_file_uri(&beta.join("secret.typ"));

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

#[test]
fn injected_libraries_include_helpers_at_the_open_documents_directory() {
    let modules = vec![("helpers.typ".to_string(), "#let greet(name) = [Hello, #name!]".to_string())];
    let msg = br#"{"method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///project/content/example/general/post.typ"}}}"#;
    let frames = maybe_inject_libraries(msg, &modules).unwrap();
    let text = String::from_utf8(frames.0).unwrap();
    assert!(text.contains("file:///project/content/example/general/helpers.typ"));
    assert!(text.contains("#let greet(name)"));
    assert!(text.contains("file:///project/content/example/general/sakka.typ"));
    assert!(!text.contains("file:///project/lib"));
}

#[test]
fn injected_library_names_cannot_escape_the_document_directory() {
    let modules = vec![("../secret.typ".to_string(), "secret".to_string()), ("safe name.typ".to_string(), "safe".to_string())];
    let msg = br#"{"method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///project/space/post.typ"}}}"#;
    let text = String::from_utf8(maybe_inject_libraries(msg, &modules).unwrap().0).unwrap();
    assert!(!text.contains("secret"));
    assert!(text.contains("safe%20name.typ"));
}

#[test]
fn library_buffers_are_read_only_and_root_checks_still_apply() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let uri = crate::api::settings::path_to_file_uri(&root.join("helpers.typ"));
    let modules = vec![("helpers.typ".to_string(), "#let greet() = [hi]".to_string())];
    let opened = serde_json::json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":crate::api::settings::path_to_file_uri(&root.join("post.typ"))}}}).to_string();
    let (_, injected) = maybe_inject_libraries(opened.as_bytes(), &modules).unwrap();
    for method in ["textDocument/didOpen", "textDocument/didChange", "textDocument/didSave", "textDocument/didClose"] {
        let message = serde_json::json!({"method":method,"params":{"textDocument":{"uri":uri}}}).to_string();
        assert!(matches!(classify_editor_message(message.as_bytes(), &root, &injected), InboundAction::Drop));
    }
    let hover = serde_json::json!({"method":"textDocument/hover","params":{"textDocument":{"uri":uri}}}).to_string();
    assert!(matches!(classify_editor_message(hover.as_bytes(), &root, &injected), InboundAction::Forward));
    let outside = br#"{"method":"textDocument/hover","params":{"textDocument":{"uri":"file:///outside/secret.typ"}}}"#;
    assert!(matches!(classify_editor_message(outside, &root, &injected), InboundAction::Drop));
}

#[test]
fn library_loader_only_reads_top_level_typst_modules_within_its_budget() {
    let tmp = TempDir::new().unwrap();
    std::fs::create_dir(tmp.path().join("lib")).unwrap();
    std::fs::write(tmp.path().join("lib/helpers.typ"), "#let greet() = [hi]").unwrap();
    std::fs::write(tmp.path().join("lib/secret.txt"), "not a module").unwrap();
    std::fs::write(tmp.path().join("lib/large.typ"), vec![b'x'; MAX_LSP_MSG_BYTES + 1]).unwrap();
    let modules = load_lsp_modules(tmp.path());
    assert_eq!(modules, vec![("helpers.typ".to_string(), "#let greet() = [hi]".to_string())]);
}


#[test]
fn post_named_like_a_library_remains_editable_and_is_not_overwritten() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let uri = crate::api::settings::path_to_file_uri(&root.join("helpers.typ"));
    let modules = vec![("helpers.typ".to_string(), "#let greet() = [hi]".to_string())];
    let open = serde_json::json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri}}}).to_string();
    assert!(matches!(classify_editor_message(open.as_bytes(), &root, &std::collections::HashSet::new()), InboundAction::Forward));
    let frames = String::from_utf8(maybe_inject_libraries(open.as_bytes(), &modules).unwrap().0).unwrap();
    assert!(!frames.contains("#let greet()"), "must not inject over the active post");
}
