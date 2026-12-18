//! Tag lists are Ribotag vocabularies kept in sakka's own tables, one per list.
//! Edits go through a Ribotag session over a `MemoryStore`, and the difference
//! is written in the caller's write transaction. Database ids are never reused.

mod diff;
mod rules;
#[cfg(test)]
mod tests;

pub mod impact;
pub mod kinds;
pub mod lists;
pub mod media;
pub mod rating;
pub mod read;
pub mod tags;
pub mod vocabulary;

pub use impact::{Impact, ListImpact, list_impact, tag_impact};
pub use kinds::{KindHue, KindPatch, create_kind, update_kind};
pub use lists::{
    LIST_ICONS, ListRef, OtherSpaces, Owner, add_to_space, create_list, delete_list,
    lists_for_space, offer, other_spaces_using, release_space_lists_in, remove_from_space,
    rename_list, set_icon, set_offered_to_all, withdraw,
};
pub use media::{MediaTag, media_tags_for, set_media_tags_in};
pub use rating::{RATING, RatingOption, rating_list, rating_options};
pub use read::{
    ImpliedTag, KindInfo, TagInfo, TagOption, TagPage, TagQuery, attachments, find_list,
    items_in_space, kind_in_list, kinds, offered_lists, offers, search_tags, tag_count,
    tag_options, tags_in_list,
};
pub use ribotag::{Cardinality, KindId, TagId};
pub use rules::site_locale;
pub use tags::{
    TagUpdate, add_alias, add_implication, create_tag, delete_tag, merge_tag, remove_alias,
    remove_implication, rename_tag, update_tag,
};
pub use vocabulary::{EditError, IdMap, edit_list_in, load_snapshot};

/// The id of a row in `tag_lists`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ListId(pub i64);
