//! The post source format: parse a complete post file, patch edited settings
//! into its TOML front matter without touching anything else, and validate
//! captured table sources. It has no Typst dependency, so it also builds for
//! `wasm32-unknown-unknown`; compiling a post stays in sakka-content.

#![warn(missing_docs)]

pub mod content;
pub mod dates;
pub mod source_error;
