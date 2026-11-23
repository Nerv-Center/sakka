use super::*;

#[test]
fn rejects_unknown_role() {
    assert!(validate_baitai_role("submit").is_ok());
    assert!(validate_baitai_role("worker").is_ok());
    assert!(validate_baitai_role("admin").is_err());
    assert!(validate_baitai_role("").is_err());
}

#[test]
fn submit_key_needs_owner_and_scope() {
    let space = || vec!["news".to_string()];
    assert!(submit_key_scope("submit", None, space(), false).is_err());
    assert!(submit_key_scope("submit", Some("ana".into()), vec![], false).is_err());
    assert!(submit_key_scope("submit", Some("ana".into()), space(), false).is_ok());
    assert!(submit_key_scope("submit", Some("ana".into()), vec![], true).is_ok());
    assert!(submit_key_scope("worker", Some("ana".into()), vec![], false).is_err());
    assert!(
        submit_key_scope("worker", None, vec![], false)
            .unwrap()
            .is_none()
    );
}
