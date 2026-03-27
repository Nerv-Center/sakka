//! Fuzz the Typst compilation pipeline.
//!
//! Feeds arbitrary Typst source to `compile_typst()` which covers:
//! - Typst parsing + evaluation
//! - html.elem() output generation
//! - Wikilink preprocessing
//! - HTML sanitization via ammonia
//!
//! The goal is to find panics, infinite loops (the fuzzer will timeout),
//! or sanitizer bypasses in the full compilation chain.

#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(source) = std::str::from_utf8(data) else { return };
    // Cap input size — Typst compilation is CPU-heavy, and the fuzzer
    // needs many iterations per second to be effective.
    if source.len() > 4096 {
        return;
    }
    let _ = sakka_content::compiler::typst_compiler::compile_typst(
        source, &[], "", "/media",
    );
});
