//! Login backoff delay bounds.

/// Login backoff max delay must be >= 300s to limit brute-force velocity.
#[test]
fn security_backoff_max_delay_is_sufficient() {
    let backoff = sakka_security::login_backoff::LoginBackoff::new(
        std::time::Duration::from_secs(crate::serve::BACKOFF_MAX_DELAY_SECS),
        std::time::Duration::from_secs(1800),
        1,
    );
    for _ in 0..20 {
        backoff.record_failure("repeated-failure");
    }
    assert!(
        backoff.delay_for("repeated-failure") >= std::time::Duration::from_secs(300),
        "backoff max delay must be at least 300s"
    );
}
