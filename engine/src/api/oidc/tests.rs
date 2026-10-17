//! OIDC handler and browser-binding regressions.

use super::*;

#[test]
fn test_sanitise_username_basic() {
    assert_eq!(sanitise_username("alice"), "alice");
    assert_eq!(sanitise_username("alice.bob"), "alice_bob");
    assert_eq!(sanitise_username("alice bob"), "alice_bob");
}

#[test]
fn test_sanitise_username_short() {
    // Very short results get padded
    let result = sanitise_username("al");
    assert!(
        result.len() >= 3,
        "result '{result}' must be at least 3 chars"
    );
}

#[test]
fn test_sanitise_username_truncate() {
    let long = "a".repeat(50);
    let result = sanitise_username(&long);
    assert!(result.len() <= 32, "result must not exceed 32 chars");
}

#[test]
fn test_derive_username_preferred() {
    let ui = serde_json::json!({ "preferred_username": "jdoe" });
    assert_eq!(derive_username(&ui), "jdoe");
}

#[test]
fn test_derive_username_login_fallback() {
    let ui = serde_json::json!({ "login": "ghuser" });
    assert_eq!(derive_username(&ui), "ghuser");
}

#[test]
fn test_derive_username_email_fallback() {
    let ui = serde_json::json!({ "email": "foo@example.com" });
    assert_eq!(derive_username(&ui), "foo");
}

#[test]
fn test_base64url_known_vectors() {
    // PKCE spec test vectors
    // sha256("abc") = ba7816bf8f01cfea414140de5dae2ec73b00361bbef0469e369bdf6c22547d
    let input = b"abc";
    let sha = Sha256::digest(input);
    let enc = base64url_encode(&sha);
    // Must only contain base64url chars (no +, /, =)
    assert!(!enc.contains('+'), "must not contain +");
    assert!(!enc.contains('/'), "must not contain /");
    assert!(!enc.contains('='), "must not contain =");
    assert_eq!(enc.len(), 43, "sha256 in base64url must be 43 chars");
}

#[test]
fn test_base64url_roundtrip_length() {
    let mut bytes = [0u8; 32];
    bytes[0] = 0xFF;
    bytes[1] = 0x00;
    bytes[2] = 0xAB;
    let enc = base64url_encode(&bytes);
    // 32 bytes → ceil(32/3)*4 - padding = 43 chars
    assert_eq!(enc.len(), 43);
}
