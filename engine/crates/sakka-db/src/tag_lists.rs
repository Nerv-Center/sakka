//! Tag lists are Ribotag vocabularies kept in sakka's own tables, one per list.
//! Edits go through a Ribotag session over a `MemoryStore`, and the difference
//! is written in the caller's write transaction. Database ids are never reused.

mod diff;
#[cfg(test)]
mod tests;
pub mod vocabulary;

pub use vocabulary::{EditError, IdMap, edit_list_in, load_snapshot};

/// The id of a row in `tag_lists`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ListId(pub i64);
