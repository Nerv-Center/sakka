use super::{DEV_MODE_BURST, effective_burst};

#[test]
fn effective_burst_inflates_only_under_dev_mode() {
    // Production (dev_mode off) keeps the base budget unchanged.
    assert_eq!(effective_burst(false, 60), 60);
    assert_eq!(effective_burst(false, 600), 600);
    // dev_mode inflates to the relaxed budget so the e2e suite (one shared
    // loopback bucket) isn't throttled on write-heavy flows.
    assert_eq!(effective_burst(true, 60), DEV_MODE_BURST);
    assert_eq!(effective_burst(true, 600), DEV_MODE_BURST);
    assert!(effective_burst(true, 60) > 60);
}
