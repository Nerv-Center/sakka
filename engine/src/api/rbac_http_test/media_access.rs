//! Router fixtures for media access.
use super::*;

// ── Tests: GET /spaces/{space}/media (readable-scoped media listing) ──────────
//
// `GET /spaces/{space}/media` is the contributor-facing counterpart to the
// admin-only `GET /admin/media?space=`. It returns one space's media to any
// caller who can READ that space, gated by `require_space_read` (404, not 403,
// for an unreadable private space). The scoping contract is security-sensitive:
//   1. a reader of space X gets X's prefix-scoped files;
//   2. the response NEVER includes another space Y's files (cross-space leak);
//   3. a non-member of a PRIVATE space gets 404 — not 403, not an empty 200;
//   4. is_private rows follow the same visibility split as GET /media and the
//      byte-serving gate (`can_view_private_media`): any member sees them in a
//      PRIVATE space; only write-role holders see them in a public/unlisted
//      space. A mere reader must not even learn they exist.

/// Insert a media row under `{space}/{name}` (or unscoped when `space` is empty).
async fn seed_media(pool: &sakka_db::Pool, space: &str, name: &str, is_private: bool) {
    let filename = if space.is_empty() {
        name.to_string()
    } else {
        format!("{space}/{name}")
    };
    sakka_db::media::upsert(
        pool,
        &sakka_db::media::MediaRow {
            filename,
            content_type: "image/png".into(),
            size: 123,
            sha256: "deadbeef".into(),
            uploaded_at: 1000,
            uploaded_by: None,
            backend: "local".into(),
            is_private,
            probe_json: None,
        },
    )
    .await
    .expect("seed_media upsert");
}

/// A reader of a public space gets that space's prefix-scoped PUBLIC media:
/// the payload never leaks a sibling space's files (cross-space isolation) nor
/// the space's own is_private rows (a caller below write role must not see
/// private metadata — same split as GET /media and the byte-serving gate).
#[tokio::test]
async fn space_media_reader_sees_own_space_not_others() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, &state.project_dir, "alpha", "public").await;
    seed_space(&state.pool, &state.project_dir, "beta", "public").await;

    // alpha's files (one public, one private — the private one must stay hidden
    // from a role-less caller) plus a beta file that must NOT surface, and an
    // unscoped root file.
    seed_media(&state.pool, "alpha", "cover.png", false).await;
    seed_media(&state.pool, "alpha", "secret.png", true).await;
    seed_media(&state.pool, "beta", "other.png", false).await;
    seed_media(&state.pool, "", "global.png", false).await;

    // A plain authenticated user with no per-space role still reads a PUBLIC space.
    let (_uid, token) = create_test_user(&state.pool, "viewer", sakka_db::users::Role::User).await;

    let resp = router(state)
        .oneshot(get_request("/spaces/alpha/media", Some(&token)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let body = body_bytes(resp).await;
    let entries: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let names: Vec<&str> = entries
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["filename"].as_str())
        .collect();

    assert!(
        names.contains(&"alpha/cover.png"),
        "own-space file must list; got {names:?}"
    );
    assert!(
        !names.contains(&"alpha/secret.png"),
        "private row must be hidden from a caller below write role; got {names:?}"
    );
    assert!(
        !names.contains(&"beta/other.png"),
        "must NOT leak sibling space's file; got {names:?}"
    );
    assert!(
        !names.contains(&"global.png"),
        "unscoped root file is not space-scoped; got {names:?}"
    );

    // Confirm the slim response shape the contributor endpoint promises:
    // filename/url/size/content_type/is_private and nothing else (no uploader).
    let cover = entries
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["filename"] == "alpha/cover.png")
        .unwrap();
    let obj = cover.as_object().unwrap();
    let mut keys: Vec<&str> = obj.keys().map(|k| k.as_str()).collect();
    keys.sort();
    assert_eq!(
        keys,
        ["content_type", "filename", "is_private", "size", "url"],
        "SpaceMediaEntry must expose exactly these fields (no uploader leak)"
    );
    assert_eq!(cover["url"], "/media/alpha/cover.png");
}

/// REGRESSION (private-media metadata leak): a caller with NO role in a PUBLIC
/// space must not see the space's is_private rows. The endpoint used to return
/// every DB row (filename/url/size/type/privacy flag) to any authenticated
/// user — an existence oracle and target list for files whose *bytes* the
/// serving gate would refuse. Public rows still list; private rows are dropped,
/// matching GET /media and `can_view_private_media`.
#[tokio::test]
async fn space_media_public_space_private_row_hidden_from_non_writer() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, &state.project_dir, "alpha", "public").await;
    seed_media(&state.pool, "alpha", "cover.png", false).await;
    seed_media(&state.pool, "alpha", "secret.png", true).await;

    // Plain authenticated user, no per-space role anywhere.
    let (_uid, token) =
        create_test_user(&state.pool, "rolefree", sakka_db::users::Role::User).await;

    let resp = router(state)
        .oneshot(get_request("/spaces/alpha/media", Some(&token)))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "a public space still lists (200) for any authenticated caller"
    );

    let body = body_bytes(resp).await;
    let entries: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let names: Vec<&str> = entries
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["filename"].as_str())
        .collect();

    assert!(
        names.contains(&"alpha/cover.png"),
        "public row must still list; got {names:?}"
    );
    assert!(
        !names.contains(&"alpha/secret.png"),
        "private row must be ABSENT for a caller with no role; got {names:?}"
    );
}

/// The flip side of the leak fix: a write-role member (author) of the same
/// PUBLIC space DOES see its private rows — the filter mirrors GET /media and
/// `can_view_private_media`, it must not over-hide from legitimate writers.
#[tokio::test]
async fn space_media_public_space_private_row_visible_to_writer() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, &state.project_dir, "alpha", "public").await;
    seed_media(&state.pool, "alpha", "cover.png", false).await;
    seed_media(&state.pool, "alpha", "secret.png", true).await;

    let (uid, token) =
        create_test_user(&state.pool, "wordsmith", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "alpha", "author").await;

    let resp = router(state)
        .oneshot(get_request("/spaces/alpha/media", Some(&token)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let body = body_bytes(resp).await;
    let entries: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let names: Vec<&str> = entries
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["filename"].as_str())
        .collect();

    assert!(
        names.contains(&"alpha/cover.png") && names.contains(&"alpha/secret.png"),
        "write-role member sees public AND private rows; got {names:?}"
    );
}

/// A non-member of a PRIVATE space gets 404 (not 403, not an empty 200) — the
/// listing must not even confirm the space exists.
#[tokio::test]
async fn space_media_private_non_member_gets_404() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, &state.project_dir, "vault", "private").await;
    seed_media(&state.pool, "vault", "ledger.png", true).await;

    let (_uid, token) =
        create_test_user(&state.pool, "outsider", sakka_db::users::Role::User).await;

    let resp = router(state)
        .oneshot(get_request("/spaces/vault/media", Some(&token)))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "non-member of a private space must get 404, not 403 or empty 200"
    );
}

/// A member (reader role) of a PRIVATE space DOES get its media.
#[tokio::test]
async fn space_media_private_member_sees_media() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, &state.project_dir, "vault", "private").await;
    seed_media(&state.pool, "vault", "ledger.png", true).await;

    let (mid, token) = create_test_user(&state.pool, "member", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, mid, "vault", "reader").await;

    let resp = router(state)
        .oneshot(get_request("/spaces/vault/media", Some(&token)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let body = body_bytes(resp).await;
    let entries: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let names: Vec<&str> = entries
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["filename"].as_str())
        .collect();
    assert!(
        names.contains(&"vault/ledger.png"),
        "private-space member must see the space's media; got {names:?}"
    );
}

/// Anonymous caller → 401 (route is on the protected sub-router; the auth
/// middleware rejects before the handler's per-space gate runs).
#[tokio::test]
async fn space_media_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, &state.project_dir, "alpha", "public").await;

    let resp = router(state)
        .oneshot(get_request("/spaces/alpha/media", None))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

// ── Tests: GET /media, POST /media, DELETE /media, PUT /media/visibility ──────

/// GET /media: unauthenticated caller → 401.
#[tokio::test]
async fn media_list_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let resp = router(state)
        .oneshot(get_request("/media", None))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// POST /media (upload): unauthenticated caller → 401 (before multipart parses).
#[tokio::test]
async fn media_upload_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    // Minimal multipart body — the middleware rejects before multipart is read.
    let req = axum::http::Request::builder()
        .method("POST")
        .uri("/media")
        .header("content-type", "multipart/form-data; boundary=----boundary")
        .body(axum::body::Body::from(b"------boundary--\r\n".to_vec()))
        .unwrap();
    let resp = router(state).oneshot(req).await.unwrap();

    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// POST /media: authenticated user with no per-space write role cannot upload to a
/// space-scoped path. The require_space_write gate fires when the multipart body
/// contains a `space` field — a user without a write role in that space is denied.
#[tokio::test]
async fn media_upload_no_write_role_denied() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "media-gate-space", "public").await;

    let (_, token) =
        create_test_user(&state.pool, "media-norole", sakka_db::users::Role::User).await;
    // No space role granted → require_space_write rejects when a space-scoped
    // upload is attempted.

    // Build a multipart body with a `space` text field and a minimal file.
    // The `space` field triggers the per-space write gate before any data is stored.
    let boundary = "----sakkatest";
    let body = format!(
        "--{boundary}\r\n\
         Content-Disposition: form-data; name=\"space\"\r\n\r\n\
         media-gate-space\r\n\
         --{boundary}\r\n\
         Content-Disposition: form-data; name=\"file\"; filename=\"x.txt\"\r\n\
         Content-Type: text/plain\r\n\r\n\
         hello\r\n\
         --{boundary}--\r\n"
    );
    let req = axum::http::Request::builder()
        .method("POST")
        .uri("/media")
        .header("cookie", format!("sakka_session={token}"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(axum::body::Body::from(body))
        .unwrap();
    let resp = router(state).oneshot(req).await.unwrap();

    assert!(
        !resp.status().is_success(),
        "user with no per-space write role must be denied space-scoped media upload; got {}",
        resp.status()
    );
}

/// DELETE /media/{*filename}: unauthenticated → 401.
#[tokio::test]
async fn media_delete_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let req = axum::http::Request::builder()
        .method("DELETE")
        .uri("/media/some-file.jpg")
        .header("content-type", "application/json")
        .body(axum::body::Body::from("{}"))
        .unwrap();
    let resp = router(state).oneshot(req).await.unwrap();

    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// DELETE /media/{*filename}: authenticated user who did NOT upload the file
/// is denied by the owner-or-admin gate.
#[tokio::test]
async fn media_delete_non_owner_denied() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (uploader_id, _) =
        create_test_user(&state.pool, "media-owner", sakka_db::users::Role::User).await;
    let (_, other_token) =
        create_test_user(&state.pool, "media-thief", sakka_db::users::Role::User).await;

    // Seed a media row owned by uploader_id (not in the default backend, so
    // the handler will hit require_owner_or_admin before doing any fs work).
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "owned-file.jpg".to_string(),
            content_type: "image/jpeg".to_string(),
            size: 100,
            sha256: "abc".to_string(),
            uploaded_at: 1000,
            uploaded_by: Some(uploader_id),
            backend: "local".to_string(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .expect("seed media row");

    let req = axum::http::Request::builder()
        .method("DELETE")
        .uri("/media/owned-file.jpg")
        .header("cookie", format!("sakka_session={other_token}"))
        .header("content-type", "application/json")
        .body(axum::body::Body::from("{}"))
        .unwrap();
    let resp = router(state).oneshot(req).await.unwrap();

    assert!(
        !resp.status().is_success(),
        "non-owner must not delete another user's media file; got {}",
        resp.status()
    );
}

/// PUT /media/visibility/{*path}: unauthenticated → 401.
#[tokio::test]
async fn media_visibility_anonymous_gets_401() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    let resp = router(state)
        .oneshot(put_request(
            "/media/visibility/some-file.jpg",
            None,
            serde_json::json!({ "is_private": true }),
        ))
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// PUT /media/visibility/{*path}: a user who neither owns the file nor has
/// space-write access cannot change its visibility.
#[tokio::test]
async fn media_visibility_non_owner_denied() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (owner_id, _) =
        create_test_user(&state.pool, "vis-owner", sakka_db::users::Role::User).await;
    let (_, other_token) =
        create_test_user(&state.pool, "vis-other", sakka_db::users::Role::User).await;

    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "vis-file.jpg".to_string(),
            content_type: "image/jpeg".to_string(),
            size: 50,
            sha256: "def".to_string(),
            uploaded_at: 2000,
            uploaded_by: Some(owner_id),
            backend: "local".to_string(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .expect("seed media for visibility test");

    let resp = router(state)
        .oneshot(put_request(
            "/media/visibility/vis-file.jpg",
            Some(&other_token),
            serde_json::json!({ "is_private": true }),
        ))
        .await
        .unwrap();

    assert!(
        !resp.status().is_success(),
        "non-owner must not change another user's file visibility; got {}",
        resp.status()
    );
}

// ── Tests: GET /media private-file filter (route-level behavioral witness) ──────
//
// `GET /media` is an INLINE FILTER, not a hard denial: the handler returns 200
// but omits files in private spaces that the caller holds no role in. A plain
// 401-on-anon test would still pass even if the filter logic were deleted, so it
// is not sufficient as a route-level gate witness.
//
// This test seeds both the DB row AND the filesystem file for the private-space
// media entry (same two-layer pattern as the handler-internal unit tests in
// `media/mod.rs`) then calls `GET /media` as a non-member and asserts:
//   (a) the response is 200  (the request succeeds — this is a filter, not a denial)
//   (b) the private filename is ABSENT from the JSON body
//
// If the handler's `private_by_name` filter were removed, all private files
// would fall through to `visible.push(entry)` and the private filename would
// appear — failing assertion (b). The test therefore FAILS if the filter drops.

/// Write `bytes` to `<project>/media/<filename>` and insert a matching DB row
/// with `is_private` set, so both halves of the `list` pipeline (filesystem +
/// DB) observe the entry. Mirrors the helper of the same name in media::tests.
async fn seed_media_file(
    state: &crate::serve::AppState,
    filename: &str,
    bytes: &[u8],
    is_private: bool,
    uploaded_by: Option<i64>,
) {
    use sha2::{Digest, Sha256};
    let media_dir = state.project_dir.join("media");
    if let Some(parent) = std::path::Path::new(filename).parent() {
        std::fs::create_dir_all(media_dir.join(parent)).unwrap();
    }
    std::fs::write(media_dir.join(filename), bytes).unwrap();

    let sha = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect::<String>();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: filename.to_string(),
            content_type: "image/png".into(),
            size: bytes.len() as i64,
            sha256: sha,
            uploaded_at: 1_700_000_000,
            uploaded_by,
            backend: "local".into(),
            is_private,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    // Persist the flag — upsert preserves it on conflict, but this call is the
    // authoritative write for `is_private` on first insert.
    sakka_db::media::set_visibility(&state.pool, filename, is_private)
        .await
        .unwrap();
}

/// GET /media: a non-member of a private space sees 200 but the private space's
/// filename is absent from the JSON body.
///
/// This is the route-level behavioral witness for the inline private-file filter
/// in `media::list`. It would FAIL if the filter were removed because every
/// filesystem entry would then fall through to the visible set and the private
/// filename would appear in the response.
#[tokio::test]
async fn media_list_non_member_omits_private_space_files() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    // Seed a private space and its owner (holds a role in the space).
    seed_space(&state.pool, tmp.path(), "ml-private", "private").await;
    let (owner_id, _) =
        create_test_user(&state.pool, "ml-owner", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, owner_id, "ml-private", "author").await;

    // Seed a public file (should appear for everyone) and a private-space file
    // (should be filtered out for non-members).
    seed_media_file(&state, "public-logo.png", b"pub", false, Some(owner_id)).await;
    seed_media_file(
        &state,
        "ml-private/secret.png",
        b"sec",
        true,
        Some(owner_id),
    )
    .await;

    // Non-member: authenticated but holds NO role on ml-private.
    let (_, visitor_token) =
        create_test_user(&state.pool, "ml-visitor", sakka_db::users::Role::User).await;

    let resp = router(state)
        .oneshot(get_request("/media", Some(&visitor_token)))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "GET /media must return 200 for authenticated non-member (filter, not denial)"
    );

    let body = body_bytes(resp).await;
    let entries: serde_json::Value =
        serde_json::from_slice(&body).expect("GET /media must return valid JSON");
    let names: Vec<&str> = entries
        .as_array()
        .expect("response must be a JSON array")
        .iter()
        .filter_map(|e| e["name"].as_str())
        .collect();

    assert!(
        names.contains(&"public-logo.png"),
        "public file must be visible to non-member; got: {names:?}"
    );
    assert!(
        !names.contains(&"ml-private/secret.png"),
        "private-space file must be filtered out for non-member; got: {names:?}"
    );
}

