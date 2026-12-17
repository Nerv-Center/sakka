//! Tag lists are Ribotag vocabularies kept in sakka's own tables, one per list.
//! Edits go through a Ribotag session over a `MemoryStore`, and the difference
//! is written in the caller's write transaction. Database ids are never reused.

mod diff;
mod rules;
#[cfg(test)]
mod tests;

pub mod impact;
pub mod kinds;
pub mod tags;
pub mod vocabulary;

pub use impact::{Impact, ListImpact, list_impact, tag_impact};
pub use kinds::{KindHue, KindPatch, create_kind, update_kind};
pub use tags::{
    add_alias, add_implication, create_tag, delete_tag, merge_tag, remove_alias,
    remove_implication, rename_tag,
};
pub use vocabulary::{EditError, IdMap, edit_list_in, load_snapshot};

/// The id of a row in `tag_lists`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ListId(pub i64);
