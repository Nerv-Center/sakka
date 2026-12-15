//! Invitation revocation must retain current authority through deletion.

use super::*;
use axum::body::Body;
use axum::http::{Method, Request, header};
use tower::ServiceExt;

enum Case {
    Admin,
    Space,
    Purge,
}

impl Case {
    fn stage(&self) -> &'static str {
        match self {
            Self::Admin => "admin-invite-delete",
            Self::Space => "space-invite-delete",
            Self::Purge => "invite-purge",
        }
    }

    fn path(&self, hash: &str) -> String {
        match self {
            Self::Admin => format!("/admin/invitations/{hash}"),
            Self::Space => format!("/spaces/news/invitations/{hash}"),
            Self::Purge => "/admin/invitations/expired".into(),
        }
    }
}

async fn held_delete_denied(case: Case) {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let username = match case {
        Case::Admin => "held-admin-invite-delete",
        Case::Space => "held-space-invite-delete",
        Case::Purge => "held-invite-purge",
    };
    let role = match case {
        Case::Space => sakka_db::users::Role::User,
        _ => sakka_db::users::Role::Admin,
    };
    if matches!(case, Case::Space) {
        crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "news", "public").await;
    }
    let (user_id, session) =
        crate::api::rbac_http_test::create_test_user(&state.pool, username, role).await;
    if matches!(case, Case::Space) {
        crate::api::rbac_http_test::grant_space_role(&state.pool, user_id, "news", "space-admin")
            .await;
    }
    let hash = match case {
        Case::Admin => "a".repeat(64),
        Case::Space => "b".repeat(64),
        Case::Purge => "c".repeat(64),
    };
    let scope = if matches!(case, Case::Space) {
        "space"
    } else {
        "site"
    };
    let scope_value = if matches!(case, Case::Space) {
        Some("news")
    } else {
        None
    };
    let expires_at = if matches!(case, Case::Purge) {
        1_i64
    } else {
        4_102_444_800_i64
    };
    sqlx::query(sakka_db::sq(
        "INSERT INTO invitations(token_hash,role,created_at,expires_at,scope_type,scope_value,message)
         VALUES($1,$2,$3,$4,$5,$6,$7)",
    ))
    .bind(&hash)
    .bind("user")
    .bind(1_i64)
    .bind(expires_at)
    .bind(scope)
    .bind(scope_value)
    .bind("CTF{held_invitation_delete}")
    .execute(&state.pool)
    .await
    .unwrap();

    let app = crate::api::router(state.clone());
    let (started, resume) =
        crate::api::auth::credential_race_tests::install(case.stage(), username);
    let request = Request::builder()
        .method(Method::DELETE)
        .uri(case.path(&hash))
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("held invitation delete must pass route admission")
        .unwrap();
    sakka_db::users::update_password_by_id(&state.pool, user_id, "new-hash")
        .await
        .unwrap();
    resume.send(()).unwrap();
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert!(
        sakka_db::invitations::find_by_token_hash(&state.pool, &hash)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn held_admin_revoke_cannot_delete_after_password_change() {
    held_delete_denied(Case::Admin).await;
}

#[tokio::test]
async fn held_space_revoke_cannot_delete_after_password_change() {
    held_delete_denied(Case::Space).await;
}

#[tokio::test]
async fn held_expired_purge_cannot_delete_after_password_change() {
    held_delete_denied(Case::Purge).await;
}
