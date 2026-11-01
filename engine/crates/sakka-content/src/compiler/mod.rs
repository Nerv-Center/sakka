//! Compiles document content through validated virtual inputs and sanitizes HTML.
//! Host filesystem discovery remains an explicit caller operation.

pub mod sanitize;
pub mod typst_compiler;
pub mod virtual_inputs;

#[cfg(test)]
mod standard_classes_tests;
