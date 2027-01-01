pub mod compiler;
pub mod config;
pub mod content;
pub mod css_addon;
pub mod css_slots;
pub mod home_portal;
pub mod identifier;
pub mod media_scope;
pub mod navigation;
pub mod page_document;
pub mod private_file;
pub mod publication_date;
pub mod publication_operation;
pub mod render;
pub mod sidebar_document;
pub mod space_page;
pub mod space_portal;
pub mod svg;
pub mod video_paths;

/// Re-export the extracted CSS-extension scanner so consumers can reach its
/// types (`ScanResult`, `Finding`, ...) through `sakka-content` without taking
/// a separate dependency.
pub use sakka_css;

/// The post source format, re-exported under the paths it had before it moved
/// into its own crate.
pub use sakka_source::{dates, source_error};
