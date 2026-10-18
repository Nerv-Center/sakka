//! Login backoff delay bounds.

/// Login backoff max delay must be >= 300s to limit brute-force velocity.
#[test]
fn security_backoff_max_delay_is_sufficient() {
    assert!(
        crate::serve::BACKOFF_MAX_DELAY_SECS >= 300,
        "backoff max delay must be at least 300s"
    );
}
