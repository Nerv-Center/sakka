//! The one mapping from tag list store refusals to answers.

use sakka_db::tag_lists::EditError;

use crate::api::ApiError;

use super::LIST_NOT_FOUND;

/// The answer for a refusal of the tag list store. A list, kind or tag the
/// route cannot reach reads as missing, with no id in the answer.
pub(super) fn edit_error(error: EditError) -> ApiError {
    match error {
        EditError::UnknownList(_) | EditError::NotOffered => ApiError::not_found(LIST_NOT_FOUND),
        EditError::NotInList { what, .. } | EditError::Removed { what, .. } => {
            ApiError::not_found(missing(what))
        }
        EditError::NameTaken { name } => {
            ApiError::conflict(format!("\"{name}\" already exists in this list"))
        }
        error @ (EditError::SeveralTagsOfKind { .. }
        | EditError::MergeAcrossKinds { .. }
        | EditError::ImplicationCycle { .. }
        | EditError::MergeCycle { .. }) => ApiError::conflict(error),
        error @ (EditError::Builtin | EditError::UsedByOtherSpaces { .. }) => {
            ApiError::forbidden(error)
        }
        error @ (EditError::SameTag { .. }
        | EditError::InvalidText { .. }
        | EditError::InstanceListOnly
        | EditError::OwnerSpace
        | EditError::ImpliesItself { .. }) => ApiError::bad_request(error),
        // Ribotag's own text names internal ids, and every refusal an editor
        // can cause has its own variant above.
        error @ (EditError::Session(_)
        | EditError::Vocabulary(_)
        | EditError::Database(_)
        | EditError::ListNotUsed { .. }
        | EditError::UnknownMedia
        | EditError::OneTagPerKind { .. }) => ApiError::internal_fault(error),
    }
}

/// The answer for a kind or tag id outside the list the route resolved.
pub(super) fn missing(what: &str) -> &'static str {
    if what == "tag" {
        "Tag not found"
    } else {
        "Kind not found"
    }
}
