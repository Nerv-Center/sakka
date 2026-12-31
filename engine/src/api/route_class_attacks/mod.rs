//! Attacks on four flaw classes through the API router and the build:
//! names that reach files outside their folder (`path_input`), sign-in and
//! link protocol checks (`authn`), values written into generated output
//! without escaping for their context (`output_escaping`), and anonymous
//! secret checks outside the shared attempt budget (`other`).
//!
//! Each test asserts the safe behaviour, so a test that fails marks an
//! attack that works. Tests that need a case-insensitive filesystem, drive
//! paths or device names are compiled only on the systems that have them.

mod authn;
mod other;
mod output_escaping;
mod path_input;

/// A post-document draft with `title`, today's shape of a new post.
fn draft(title: &str) -> serde_json::Value {
    let raw = format!("---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\n---\nBody\n");
    let document = sakka_content::content::source_envelope::SourceEnvelope::parse(raw)
        .expect("draft source")
        .draft();
    serde_json::to_value(document).expect("draft JSON")
}
