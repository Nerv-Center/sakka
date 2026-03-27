//! Fuzz the ammonia HTML sanitizer.
//!
//! Feeds arbitrary HTML to `sanitize_html()` and asserts that dangerous
//! content never survives. A crash here means either:
//! - ammonia panicked on malformed HTML (bug in ammonia)
//! - a sanitizer bypass was found (security vulnerability)

#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(html) = std::str::from_utf8(data) else { return };
    let clean = sakka_content::compiler::sanitize::sanitize_html(html);

    // Safety invariants — if any of these fire, the sanitizer has a bypass.
    assert!(
        !clean.contains("<script"),
        "sanitizer bypass: <script> survived",
    );
    assert!(
        !clean.to_lowercase().contains("javascript:"),
        "sanitizer bypass: javascript: URL survived",
    );
    // Event handlers use on* attributes — ammonia strips unknown attrs,
    // but verify the most critical ones explicitly.
    for handler in ["onclick", "onerror", "onload", "onmouseover"] {
        assert!(
            !clean.to_lowercase().contains(handler),
            "sanitizer bypass: {handler} survived",
        );
    }
});
