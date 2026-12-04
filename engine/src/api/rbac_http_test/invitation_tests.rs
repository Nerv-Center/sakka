//! Invitation route authorization tests extracted from the RBAC suite.

use super::*;

/// GET /spaces/{space}/invitations by a space-admin → 200 (handler runs).
#[tokio::test]
async fn space_invitations_list_space_admin_gets_200() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;

    seed_space(&state.pool, tmp.path(), "listspace", "public").await;
    let (uid, token) = create_test_user(&state.pool, "sa-list", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "listspace", "space-admin").await;

    let resp = router(state)
        .oneshot(get_request("/spaces/listspace/invitations", Some(&token)))
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "space-admin must get 200 on GET /spaces/{{space}}/invitations"
    );
}
