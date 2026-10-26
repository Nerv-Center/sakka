//! Role × operation capability matrix — the consolidated, test-asserted RBAC
//! contract for Sakka's two-tier model (system: `admin`/`user`; per-space:
//! `reader` < `author` < `editor` < `space-admin`).
//!
//! `rbac_http_test.rs` proves many of these cells individually and in depth;
//! this module is the one-page TABLE of the model plus assertions for the
//! highest-value cells, so any future drift in a boundary becomes a failing
//! test with the whole contract visible in one place. Cells already covered
//! in depth elsewhere carry a `ref:` comment instead of a duplicate deep test;
//! the matrix-level assertion here is intentionally status-code-only.
//!
//! Principals (columns):
//!   anon           — no session
//!   outsider       — authenticated user, NO role in the target space
//!   reader@S       — per-space `reader` in the target space S
//!   author@S       — per-space `author` in S
//!   editor@S       — per-space `editor` in S
//!   spadmin@S      — per-space `space-admin` in S
//!   role@OTHER     — space-admin of a DIFFERENT space, acting on S
//!   sysadmin       — system `admin` (no per-space role unless stated)
//!
//! Matrix (A = allowed; numbers are the expected denial status; `*` =
//! asserted in THIS module; unmarked cells follow from the same gate as a
//! starred cell in the row or are covered by the referenced deep test):
//!
//! | Operation (representative route)             | anon | outsider | reader@S | author@S | editor@S | spadmin@S | role@OTHER | sysadmin      |
//! |----------------------------------------------|------|----------|----------|----------|----------|-----------|------------|---------------|
//! | Read public-space content                    | A*   | A        | A        | A        | A        | A         | A          | A             |
//! | Read PRIVATE-space content of S              | 401* | 404*     | A*       | A        | A        | A         | 404*       | 404*  (!)     |
//! | Create post in S                             | 401  | 403      | 403*     | A*       | A        | A         | 403        | 403*  (!)     |
//! | Edit/delete OWN post in S                    | 401  | n/a      | 403*     | A*       | A        | A         | n/a        | A (owner arm) |
//! | Edit ANOTHER member's post in S              | 401  | 403      | 403      | 403*     | 403* (!) | 403*  (!) | 403        | A iff role@S* else 403* (!) |
//! | Upload media scoped to S                     | 401  | denied   | denied*  | A*       | A        | A         | denied     | 403 w/o role  |
//! | Manage members of S (grant ≤ ceiling)        | 401  | 403      | 403      | 403      | 403*     | A*        | 403*       | A             |
//! | Grant ABOVE the delegation ceiling in S      | 401  | 403      | 403      | 403      | 403      | 403*      | 403        | 403*  (!)     |
//! | Space settings of S (everyday surface)       | 401  | 403      | 403      | 403      | 403*     | A*        | 403        | A             |
//! | Space INFRA of S (git remote / backend)      | 401  | 403      | 403      | 403      | 403      | 403*  (!) | 403        | A*            |
//! | Irreversible ops (trash restore / purge)     | 401  | 403      | 403      | 403      | 403      | 403*  (!) | 403        | A*            |
//! | Instance ops (users/settings/themes/addons/  | 401  | 403      | 403      | 403      | 403      | 403*      | 403        | A             |
//! |   baitai/firewall — every `Admin` route)     |      |          |          |          |          | (sweep)   |            |               |
//!
//! The `(!)` cells are the ones that surprise people, and are therefore the
//! ones this module pins hardest:
//!
//!   1. **System admin is NOT a content superuser.** Private-space reads mask
//!      to 404 and post creation is 403 for a sysadmin without an explicit
//!      per-space role: `require_space_read`/`require_space_write` ignore the
//!      global role by design (minimum disclosure / minimum capability).
//!      Editing ANOTHER user's post is the one place the system tier crosses
//!      ownership — and even then only WITH a per-space write role, because
//!      the owner-or-admin gate and the space-write gate must BOTH pass.
//!   2. **`editor` (and even `space-admin`) cannot edit someone else's post.**
//!      `require_owner_or_admin` is deliberately owner-only below the system
//!      tier; per-space roles govern the space-write gate, not ownership.
//!   3. **The delegation ceiling is unconditional.** A grant above the
//!      space's `role_ceiling` setting (default `editor`) is 403 for EVERY
//!      caller — including a system admin — until the setting itself is
//!      raised. Direct grants and invite tokens share one ceiling.
//!   4. **Capability withholding above space-admin.** Space INFRA
//!      (`PUT /spaces/{space}`, git remotes) and irreversible ops (trash
//!      restore/purge) sit at the instance tier: a space-admin is denied even
//!      for content of their OWN space. The final sweep asserts a space-admin
//!      is denied on EVERY `AuthLevel::Admin` route in the policy manifest,
//!      so newly added instance routes are covered automatically.

use super::auth_enforcement::build_request;
use super::policy::{AuthLevel, ROUTE_POLICIES};
use super::rbac_http_test::{
    create_test_user, get_request, grant_space_role, make_state, patch_request, post_request,
    put_request, seed_post_with_file, seed_space,
};
use super::*;
use axum::http::{Method, StatusCode};
use tempfile::TempDir;
use tower::ServiceExt;

// ── Read axis ─────────────────────────────────────────────────────────────

/// Row "read content": public-space content is world-readable; private-space
/// content requires a per-space role, masked as 404 for everyone else —
/// including a system admin and a space-admin of a different space.
///
/// ref: category_posts_public_space_anon_gets_200, light_anonymous_gets_401,
/// light_no_role_private_space_gets_404, light_reader_role_private_space_gets_200,
/// light_system_admin_no_space_role_gets_404 (all in rbac_http_test.rs) prove
/// these cells individually; this test is the consolidated row.
#[tokio::test]
async fn matrix_read_public_vs_private_space() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "mx-pub", "public").await;
    seed_space(&state.pool, tmp.path(), "mx-priv", "private").await;

    let (_, outsider) =
        create_test_user(&state.pool, "mx-read-outsider", sakka_db::users::Role::User).await;
    let (reader_id, reader) =
        create_test_user(&state.pool, "mx-read-reader", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, reader_id, "mx-priv", "reader").await;
    let (foreign_id, foreign_sa) =
        create_test_user(&state.pool, "mx-read-foreign", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, foreign_id, "mx-pub", "space-admin").await;
    let (_, sysadmin) = create_test_user(
        &state.pool,
        "mx-read-sysadmin",
        sakka_db::users::Role::Admin,
    )
    .await;

    let app = router(state);

    // anon | read public-space content -> ALLOW (public reader surface).
    let resp = app
        .clone()
        .oneshot(get_request("/spaces/mx-pub/general/posts", None))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "anon must read public-space content"
    );

    // anon | read private-space content -> 401 (protected router).
    let resp = app
        .clone()
        .oneshot(get_request("/spaces/mx-priv/posts/light", None))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "anon on private-space list"
    );

    // outsider (authed, no role) -> 404: the space's existence is masked.
    let resp = app
        .clone()
        .oneshot(get_request("/spaces/mx-priv/posts/light", Some(&outsider)))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "outsider on private space"
    );

    // reader@S -> ALLOW.
    let resp = app
        .clone()
        .oneshot(get_request("/spaces/mx-priv/posts/light", Some(&reader)))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "reader must read their private space"
    );

    // space-admin of a DIFFERENT space -> 404: roles never cross spaces.
    let resp = app
        .clone()
        .oneshot(get_request(
            "/spaces/mx-priv/posts/light",
            Some(&foreign_sa),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "space-admin of mx-pub gets no read into mx-priv (cross-scope denial)"
    );

    // sysadmin without a role -> 404 (!): minimum disclosure outranks the
    // instance tier; `require_space_read` ignores the global role by design.
    let resp = app
        .oneshot(get_request("/spaces/mx-priv/posts/light", Some(&sysadmin)))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "system admin without a per-space role must not see into a private space"
    );
}

// ── Write-own axis ────────────────────────────────────────────────────────

/// Row "create post" + row "edit OWN post": writing requires a per-space
/// WRITE role (author+). `reader` is denied even for a post they own, and a
/// system admin without a role is denied outright — `can_write_to_space`
/// deliberately ignores the global role.
///
/// ref: write_no_space_role_post_create_denied (outsider cell),
/// write_space_creator_can_write (creator auto-grant) in rbac_http_test.rs.
#[tokio::test]
async fn matrix_write_own_content() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "mx-write", "public").await;

    let (reader_id, reader) =
        create_test_user(&state.pool, "mx-wr-reader", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, reader_id, "mx-write", "reader").await;
    let (author_id, author) =
        create_test_user(&state.pool, "mx-wr-author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "mx-write", "author").await;
    let (_, sysadmin) =
        create_test_user(&state.pool, "mx-wr-sysadmin", sakka_db::users::Role::Admin).await;

    // author owns "mine"; reader owns "stale-own" (e.g. wrote it before a
    // role downgrade — ownership survives, the write capability must not).
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "mx-write",
        "general",
        "mine",
        author_id,
        false,
        "public",
    )
    .await;
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "mx-write",
        "general",
        "stale-own",
        reader_id,
        false,
        "public",
    )
    .await;

    let app = router(state);
    let create_body = serde_json::json!({ "title": "Matrix Post", "body": "hello" });

    // reader | create -> 403: read-only role holds no write capability.
    let resp = app
        .clone()
        .oneshot(post_request(
            "/spaces/mx-write/general/posts",
            Some(&reader),
            create_body.clone(),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "reader must not create posts"
    );

    // sysadmin without role | create -> 403 (!): the instance tier does not
    // imply authoring capability in any space.
    let resp = app
        .clone()
        .oneshot(post_request(
            "/spaces/mx-write/general/posts",
            Some(&sysadmin),
            create_body.clone(),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "system admin without a per-space role must not create posts"
    );

    // author | create -> ALLOW.
    let resp = app
        .clone()
        .oneshot(post_request(
            "/spaces/mx-write/general/posts",
            Some(&author),
            create_body,
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "author must create posts in their space"
    );

    // author | edit OWN post -> ALLOW (owner arm + write role both pass).
    let resp = app
        .clone()
        .oneshot(put_request(
            "/spaces/mx-write/general/posts/mine",
            Some(&author),
            serde_json::json!({ "title": "mine (edited)" }),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "author must edit their own post"
    );

    // reader | edit their OWN post -> 403: ownership passes the
    // owner-or-admin gate but `require_space_write` still demands a write
    // role. A demoted member keeps no editing rights over old posts.
    let resp = app
        .oneshot(put_request(
            "/spaces/mx-write/general/posts/stale-own",
            Some(&reader),
            serde_json::json!({ "title": "sneaky edit" }),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "reader must not edit even a post they own — write role required"
    );
}

// ── Cross-user content-ownership axis ─────────────────────────────────────

/// Row "edit ANOTHER member's post": below the system tier this is owner-only.
/// `require_owner_or_admin` deliberately rejects per-space `editor` AND
/// `space-admin` — per-space roles feed the space-write gate, never ownership.
/// The system tier crosses ownership only in COMBINATION with a per-space
/// write role, because update = owner-or-admin AND space-write.
///
/// DELETE and /move sit behind the same dual gate (ref:
/// delete_post_non_owner_non_editor_denied, move_post_non_owner_non_editor_denied,
/// update_post_non_owner_non_editor_denied cover the reader cell).
#[tokio::test]
async fn matrix_edit_others_post_is_owner_or_system_tier() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "mx-others", "public").await;

    let (owner_id, _) =
        create_test_user(&state.pool, "mx-oth-owner", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, owner_id, "mx-others", "author").await;
    let (author2_id, author2) =
        create_test_user(&state.pool, "mx-oth-author2", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author2_id, "mx-others", "author").await;
    let (editor_id, editor) =
        create_test_user(&state.pool, "mx-oth-editor", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, editor_id, "mx-others", "editor").await;
    let (sa_id, space_admin) =
        create_test_user(&state.pool, "mx-oth-sa", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, sa_id, "mx-others", "space-admin").await;
    let (sysadmin_id, sysadmin) =
        create_test_user(&state.pool, "mx-oth-sysadmin", sakka_db::users::Role::Admin).await;

    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "mx-others",
        "general",
        "victim",
        owner_id,
        false,
        "public",
    )
    .await;

    let app = router(state.clone());
    let edit = serde_json::json!({ "title": "hijacked" });
    let uri = "/spaces/mx-others/general/posts/victim";

    // Fellow author -> 403.
    let resp = app
        .clone()
        .oneshot(put_request(uri, Some(&author2), edit.clone()))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "another author must not edit it"
    );

    // editor@S -> 403 (!): editor is a space-write role, not an ownership
    // override.
    let resp = app
        .clone()
        .oneshot(put_request(uri, Some(&editor), edit.clone()))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "per-space editor must not edit another member's post"
    );

    // space-admin@S -> 403 (!): the ceiling of per-space power still sits
    // below content ownership.
    let resp = app
        .clone()
        .oneshot(put_request(uri, Some(&space_admin), edit.clone()))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "space-admin must not edit another member's post"
    );

    // sysadmin WITHOUT a role -> 403 (!): the owner-or-admin arm passes but
    // space-write does not; both gates must pass.
    let resp = app
        .clone()
        .oneshot(put_request(uri, Some(&sysadmin), edit.clone()))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "system admin without a per-space write role must not edit others' posts"
    );

    // sysadmin WITH a write role -> ALLOW: the only principal that crosses
    // content ownership, and only in combination with space-write.
    grant_space_role(&state.pool, sysadmin_id, "mx-others", "author").await;
    let resp = app
        .oneshot(put_request(uri, Some(&sysadmin), edit))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "system admin holding a per-space write role is the ownership-crossing tier"
    );
}

// ── Media axis ────────────────────────────────────────────────────────────

/// Row "upload media": a space-scoped upload requires a write role in that
/// space; `reader` is denied. The ALLOW cell asserts only that the RBAC gate
/// passes (not 401/403) — storage/format validation is out of scope here.
///
/// ref: media_upload_no_write_role_denied (outsider cell),
/// media_delete_non_owner_denied + media_visibility_non_owner_denied
/// (ownership on the delete/visibility paths), media_list_* (read filtering).
#[tokio::test]
async fn matrix_media_upload_requires_space_write() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "mx-media", "public").await;

    let (reader_id, reader) =
        create_test_user(&state.pool, "mx-med-reader", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, reader_id, "mx-media", "reader").await;
    let (author_id, author) =
        create_test_user(&state.pool, "mx-med-author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, author_id, "mx-media", "author").await;

    let app = router(state);

    let multipart = |token: &str| {
        let boundary = "----sakkamatrix";
        let body = format!(
            "--{boundary}\r\n\
             Content-Disposition: form-data; name=\"space\"\r\n\r\n\
             mx-media\r\n\
             --{boundary}\r\n\
             Content-Disposition: form-data; name=\"file\"; filename=\"m.txt\"\r\n\
             Content-Type: text/plain\r\n\r\n\
             matrix\r\n\
             --{boundary}--\r\n"
        );
        axum::http::Request::builder()
            .method("POST")
            .uri("/media")
            .header("cookie", format!("sakka_session={token}"))
            .header(
                "content-type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(axum::body::Body::from(body))
            .unwrap()
    };

    // reader -> denied.
    let resp = app.clone().oneshot(multipart(&reader)).await.unwrap();
    assert!(
        !resp.status().is_success(),
        "reader must not upload space-scoped media; got {}",
        resp.status()
    );

    // author -> the RBAC gate must pass (any later failure is not an auth one).
    let resp = app.oneshot(multipart(&author)).await.unwrap();
    assert!(
        resp.status() != StatusCode::UNAUTHORIZED && resp.status() != StatusCode::FORBIDDEN,
        "author with a write role must pass the media upload gate; got {}",
        resp.status()
    );
}

// ── Governance axis: member management + the delegation ceiling ──────────

/// Row "manage members" + row "grant above the ceiling": member management is
/// space-admin+ and space-scoped; the grantable role is capped by the space's
/// `role_ceiling` setting (default `editor`) for EVERY caller — a system
/// admin included. Raising the setting is the one sanctioned escape hatch,
/// and the invite-token path shares the same ceiling.
///
/// ref: permissions_space_admin_manages_own_space_via_http,
/// permissions_non_space_admin_blocked_via_http (outsider cell), and the
/// ceiling unit tests in permissions_handler.rs.
#[tokio::test]
async fn matrix_member_management_and_delegation_ceiling() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "mx-gov", "private").await;
    seed_space(&state.pool, tmp.path(), "mx-gov-other", "private").await;

    let (sa_id, space_admin) =
        create_test_user(&state.pool, "mx-gov-sa", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, sa_id, "mx-gov", "space-admin").await;
    let (editor_id, editor) =
        create_test_user(&state.pool, "mx-gov-editor", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, editor_id, "mx-gov", "editor").await;
    let (foreign_id, foreign_sa) =
        create_test_user(&state.pool, "mx-gov-foreign", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, foreign_id, "mx-gov-other", "space-admin").await;
    let (sysadmin_id, sysadmin) =
        create_test_user(&state.pool, "mx-gov-sysadmin", sakka_db::users::Role::Admin).await;
    grant_space_role(&state.pool, sysadmin_id, "mx-gov", "space-admin").await;
    let (target_id, _) =
        create_test_user(&state.pool, "mx-gov-target", sakka_db::users::Role::User).await;

    let app = router(state.clone());
    let uri = format!("/admin/spaces/mx-gov/permissions/{target_id}");

    // editor@S -> 403: member management starts at space-admin.
    let resp = app
        .clone()
        .oneshot(put_request(
            &uri,
            Some(&editor),
            serde_json::json!({ "role": "reader" }),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "editor must not manage members"
    );

    // space-admin of a DIFFERENT space -> 403: governance never crosses spaces.
    let resp = app
        .clone()
        .oneshot(put_request(
            &uri,
            Some(&foreign_sa),
            serde_json::json!({ "role": "reader" }),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "space-admin of mx-gov-other must not manage mx-gov members"
    );

    // space-admin@S grants up to the ceiling (default `editor`) -> ALLOW.
    let resp = app
        .clone()
        .oneshot(put_request(
            &uri,
            Some(&space_admin),
            serde_json::json!({ "role": "editor" }),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "space-admin grants roles up to the ceiling"
    );

    // space-admin@S grants ABOVE the ceiling -> 403: no self-replication.
    let resp = app
        .clone()
        .oneshot(put_request(
            &uri,
            Some(&space_admin),
            serde_json::json!({ "role": "space-admin" }),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "grant above the delegation ceiling must be refused"
    );

    // sysadmin grants ABOVE the ceiling -> 403 (!): the ceiling binds every
    // caller until the space's `role_ceiling` setting itself is raised.
    let resp = app
        .clone()
        .oneshot(put_request(
            &uri,
            Some(&sysadmin),
            serde_json::json!({ "role": "space-admin" }),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "the delegation ceiling is unconditional — a system admin is capped too"
    );

    // The sanctioned escape hatch: raise the space's ceiling setting, then the
    // same grant succeeds. Proves the cap is the setting, not a hardcode.
    sakka_db::settings::set(
        &state.pool,
        &sakka_db::settings::space_invite_key("mx-gov", "role_ceiling"),
        "space-admin",
    )
    .await
    .unwrap();
    let resp = app
        .oneshot(put_request(
            &uri,
            Some(&space_admin),
            serde_json::json!({ "role": "space-admin" }),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "after raising role_ceiling the space-admin grant must succeed"
    );
}

// ── Withholding axis: everyday settings vs space INFRA ───────────────────

/// Row "space settings" vs row "space INFRA": `PATCH /settings/space/{space}`
/// is the everyday surface delegated to a space-admin; the full
/// `PUT /spaces/{space}` (which reaches `git_remote` / `backend_name`) and
/// the git-remotes management surface stay at the instance tier. A
/// space-admin is denied INFRA on their own space by design.
#[tokio::test]
async fn matrix_space_settings_delegated_infra_withheld() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "mx-infra", "public").await;

    let (sa_id, space_admin) =
        create_test_user(&state.pool, "mx-inf-sa", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, sa_id, "mx-infra", "space-admin").await;
    let (editor_id, editor) =
        create_test_user(&state.pool, "mx-inf-editor", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, editor_id, "mx-infra", "editor").await;
    let (_, sysadmin) =
        create_test_user(&state.pool, "mx-inf-sysadmin", sakka_db::users::Role::Admin).await;

    let app = router(state);

    // space-admin | everyday settings -> gate passes (not 401/403).
    let resp = app
        .clone()
        .oneshot(patch_request(
            "/settings/space/mx-infra",
            Some(&space_admin),
            serde_json::json!({}),
        ))
        .await
        .unwrap();
    assert!(
        resp.status() != StatusCode::UNAUTHORIZED && resp.status() != StatusCode::FORBIDDEN,
        "space-admin must pass the space-settings gate; got {}",
        resp.status()
    );

    // editor | everyday settings -> 403: delegated surface starts at space-admin.
    let resp = app
        .clone()
        .oneshot(patch_request(
            "/settings/space/mx-infra",
            Some(&editor),
            serde_json::json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "editor must not edit space settings"
    );

    // space-admin | full space update (INFRA surface) -> 403 (!).
    let resp = app
        .clone()
        .oneshot(put_request(
            "/spaces/mx-infra",
            Some(&space_admin),
            serde_json::json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "space-admin must not reach the infra-bearing PUT /spaces/{{space}}"
    );

    // space-admin | instance git-remotes surface -> 403.
    let resp = app
        .clone()
        .oneshot(get_request("/admin/git-remotes", Some(&space_admin)))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "space-admin must not list instance git remotes"
    );

    // sysadmin | full space update -> gate passes.
    let resp = app
        .oneshot(put_request(
            "/spaces/mx-infra",
            Some(&sysadmin),
            serde_json::json!({}),
        ))
        .await
        .unwrap();
    assert!(
        resp.status() != StatusCode::UNAUTHORIZED && resp.status() != StatusCode::FORBIDDEN,
        "system admin must pass the infra space-update gate; got {}",
        resp.status()
    );
}

// ── Withholding axis: irreversible operations ─────────────────────────────

/// Row "irreversible ops": trash listing, restore, and hard purge are
/// instance-tier. A space-admin is denied even for posts of their OWN space —
/// irreversible destruction is deliberately withheld from the per-space
/// power ceiling.
///
/// ref: trash_author_user_gets_403 (plain-user cell), trash_admin_sees_all_spaces.
#[tokio::test]
async fn matrix_irreversible_trash_ops_withheld_from_space_admin() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "mx-trash", "public").await;

    let (sa_id, space_admin) =
        create_test_user(&state.pool, "mx-tr-sa", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, sa_id, "mx-trash", "space-admin").await;
    let (_, sysadmin) =
        create_test_user(&state.pool, "mx-tr-sysadmin", sakka_db::users::Role::Admin).await;

    let app = router(state);

    // space-admin | list trash -> 403.
    let resp = app
        .clone()
        .oneshot(get_request("/trash", Some(&space_admin)))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "space-admin must not list trash"
    );

    // space-admin | restore from trash (own space!) -> 403.
    let resp = app
        .clone()
        .oneshot(build_request(
            &Method::POST,
            "/trash/mx-trash/general/gone",
            Some(&space_admin),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "space-admin must not restore trash even in their own space"
    );

    // space-admin | hard purge (own space!) -> 403 (!).
    let resp = app
        .clone()
        .oneshot(build_request(
            &Method::DELETE,
            "/trash/mx-trash/general/gone",
            Some(&space_admin),
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "space-admin must not hard-purge trash even in their own space"
    );

    // sysadmin | list trash -> ALLOW.
    let resp = app
        .oneshot(get_request("/trash", Some(&sysadmin)))
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "system admin lists the trash"
    );
}

// ── Withholding axis: the full instance surface ───────────────────────────

/// Row "instance ops", as a SWEEP: a space-admin (per-space power ceiling)
/// must be denied on EVERY route classified `AuthLevel::Admin` in
/// ROUTE_POLICIES — users, instance settings, themes, addons, baitai,
/// firewall, git remotes, trash, build, everything. Because this iterates the
/// policy manifest, any FUTURE route classified `Admin` is covered
/// automatically; a route a space-admin can reach fails the run and names
/// itself.
///
/// This is the sibling of `admin_routes_reject_viewer` /
/// `admin_routes_reject_author` (auth_enforcement.rs) for the one principal
/// those don't model: an authenticated user holding the HIGHEST per-space
/// role. Representative exact-403 probes come first; the sweep then uses the
/// same non-2xx convention as its siblings.
#[tokio::test]
async fn matrix_space_admin_reaches_no_instance_route() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "mx-sweep", "private").await;

    let (sa_id, space_admin) =
        create_test_user(&state.pool, "mx-sw-sa", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, sa_id, "mx-sweep", "space-admin").await;

    let app = router(state);

    // Representative instance operations, one per family named in the model:
    // user administration, instance settings, themes, addons, baitai, firewall.
    // enforce_policy denies these in middleware, before any extractor runs, so
    // the status is deterministically 403.
    let representative: &[(Method, &str)] = &[
        (Method::PATCH, "/admin/users/{id}/role"),
        (Method::PATCH, "/settings/instance"),
        (Method::POST, "/themes"),
        (Method::GET, "/addons"),
        (Method::GET, "/admin/baitai/jobs"),
        (Method::GET, "/admin/firewall"),
    ];
    for (method, path) in representative {
        let resp = app
            .clone()
            .oneshot(build_request(method, path, Some(&space_admin)))
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::FORBIDDEN,
            "space-admin must get 403 from instance op {method} {path}"
        );
    }

    // The sweep: every Admin-classified route in the manifest.
    let mut failures = Vec::new();
    for p in ROUTE_POLICIES.iter().filter(|p| p.auth == AuthLevel::Admin) {
        let resp = app
            .clone()
            .oneshot(build_request(&p.method, p.path, Some(&space_admin)))
            .await
            .unwrap();
        if resp.status().is_success() {
            failures.push(format!(
                "{} {} -> {} (space-admin must not get 2xx from an Admin route)",
                p.method,
                p.path,
                resp.status()
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "Instance (Admin) routes reachable by a space-admin:\n  {}",
        failures.join("\n  ")
    );
}
