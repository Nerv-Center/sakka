use super::token_authenticates_user_routes;

#[test]
fn only_user_scope_authenticates_user_routes() {
    assert!(token_authenticates_user_routes("user"));
    assert!(!token_authenticates_user_routes("baitai"));
    assert!(!token_authenticates_user_routes("anything-else"));
}
