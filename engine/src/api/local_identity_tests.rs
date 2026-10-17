use super::*;

#[test]
fn local_identity_combines_username_and_host() {
    assert_eq!(
        local_identity("alice", "my-sakka.example.com"),
        "alice@my-sakka.example.com"
    );
}

#[test]
fn local_identity_lowercases_host_only() {
    // Local part is case-sensitive (some email systems care);
    // host part normalized to lowercase per RFC-ish convention.
    assert_eq!(
        local_identity("Alice", "MyInstance.Example.COM"),
        "Alice@myinstance.example.com"
    );
}

#[test]
fn local_identity_uses_localhost_when_host_empty() {
    // Empty / unset config should not silently produce "alice@".
    assert_eq!(local_identity("alice", ""), "alice@localhost");
}
