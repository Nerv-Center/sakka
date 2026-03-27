//! Fuzz the wikilink preprocessor.
//!
//! `preprocess_wikilinks()` transforms `[[slug]]` and `[[slug|text]]`
//! into Typst `html.elem()` calls. This must never panic on any input,
//! and must never produce malformed Typst that causes the subsequent
//! compilation step to hang.

#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(source) = std::str::from_utf8(data) else { return };
    let _ = sakka_content::compiler::typst_compiler::preprocess_wikilinks(source);
});
