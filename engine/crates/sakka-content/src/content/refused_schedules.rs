//! Posts whose publication time does not publish them, because their
//! author, or the account that set the time, lost access before it passed.
//!
//! The rule is that of the SQL in sakka-db's `reach::refused_schedule`, for
//! callers that read the time from a post's source.

use crate::content::published_inputs::PostLocation;
use std::collections::BTreeMap;

/// The addresses of the refused posts, each with the publication time that is
/// refused, as its index row stores it. A source with another time has been
/// scheduled again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RefusedSchedules(BTreeMap<PostLocation, String>);

impl RefusedSchedules {
    /// Whether the publication time `publish_at` in the source of the post at
    /// `location` does not publish it.
    pub fn refuses(&self, location: &PostLocation, publish_at: Option<&str>) -> bool {
        publish_at.is_some_and(|time| self.0.get(location).is_some_and(|refused| refused == time))
    }
}

impl FromIterator<(PostLocation, String)> for RefusedSchedules {
    fn from_iter<T: IntoIterator<Item = (PostLocation, String)>>(posts: T) -> Self {
        Self(posts.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_time_of_the_row_is_refused() {
        let post = |slug: &str| PostLocation {
            space: "desk".into(),
            category: "general".into(),
            slug: slug.into(),
        };
        let time = "2026-01-01T00:00:00Z";
        let refused: RefusedSchedules = [(post("refused"), time.to_owned())].into_iter().collect();
        assert!(refused.refuses(&post("refused"), Some(time)));
        assert!(!refused.refuses(&post("refused"), Some("2027-01-01T00:00:00Z")));
        assert!(!refused.refuses(&post("refused"), None));
        assert!(!refused.refuses(&post("other"), Some(time)));
    }
}
