//! Imports bounded public data into captured authoring snapshots.
//! Fetching never runs inside a compiler or a public page request.
pub(crate) mod fetch;
mod mapping;
pub(crate) mod policy;
pub(crate) mod service;
