//! Fuzz the ammonia HTML sanitizer.
//!
//! Feeds arbitrary HTML to `sanitize_html()` and asserts that dangerous
//! content never survives. A crash here means either:
//! - ammonia panicked on malformed HTML (bug in ammonia)
//! - a sanitizer bypass was found (security vulnerability)

#![no_main]
use libfuzzer_sys::fuzz_target;
use regex::Regex;
use std::sync::LazyLock;

// `<script` opener anywhere in serialized output, case-insensitive.
// ammonia strips all script elements, so any survivor is a bypass.
static RE_SCRIPT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<\s*script[\s/>]").unwrap());

// `on*=` event-handler attribute in attribute position (preceded by
// whitespace inside a tag opener). Substring matching on text content
// would false-positive on legitimate words like "onload tracking".
static RE_EVENT_ATTR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)<[^>]*\son[a-z]+\s*="#).unwrap());

// `javascript:` only in URL-attribute value position. We accept some
// false-positives on `<a>foo:javascript:bar</a>`-style content because
// that string is not parsed as a URL by browsers; the structural concern
// is `href="javascript:..."`-style attribute values.
static RE_JS_URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)=\s*['"]?\s*javascript:"#).unwrap()
});

fuzz_target!(|data: &[u8]| {
    let Ok(html) = std::str::from_utf8(data) else { return };
    let clean = sakka_content::compiler::sanitize::sanitize_html(html);

    assert!(
        !RE_SCRIPT.is_match(&clean),
        "sanitizer bypass: <script> survived\ninput: {html:?}\noutput: {clean:?}",
    );
    assert!(
        !RE_EVENT_ATTR.is_match(&clean),
        "sanitizer bypass: on*= event-handler attribute survived\ninput: {html:?}\noutput: {clean:?}",
    );
    assert!(
        !RE_JS_URL.is_match(&clean),
        "sanitizer bypass: javascript: URL in attribute value survived\ninput: {html:?}\noutput: {clean:?}",
    );
});
