//! When a post's `publish_at` holds it back.
//!
//! The site build, every read check and the SQL in sakka-db's `reach::due`
//! follow one rule. No value, or an empty one, holds nothing back. A time
//! [`parse_rfc3339`](crate::dates::parse_rfc3339) accepts holds the post back
//! until then. Text it refuses holds the post back until the text is fixed,
//! and the site build reports each post it hides this way.

use crate::dates;

/// A post the site build hid because its `publish_at` is not a time.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct InvalidPublishAt {
    /// The post's address, `space/category/slug`.
    pub post: String,
    /// Its `publish_at` text, as stored.
    pub publish_at: String,
}

/// Whether `publish_at` keeps a post hidden now.
pub fn hidden_by_publish_at(publish_at: Option<&str>) -> bool {
    match publish_at {
        None | Some("") => false,
        Some(text) => !dates::parse_rfc3339(text).is_ok_and(|time| !time.is_after(dates::now())),
    }
}

/// Whether `text` is a `publish_at` value that is not a time, which keeps the
/// post hidden until it is fixed. An empty value is no time, not a wrong one.
pub fn is_invalid(text: &str) -> bool {
    !text.is_empty() && dates::parse_rfc3339(text).is_err()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_time_that_has_passed_or_no_time_shows_the_post() {
        for shown in [None, Some(""), Some("2000-01-01T00:00:00Z")] {
            assert!(!hidden_by_publish_at(shown), "{shown:?}");
        }
        for hidden in [
            "9999-12-31T00:00:00Z",
            "9999-12-31T23:59:60.5-23:59",
            "2000-01-01",
            "2000-01-01T00:00:00",
            "not a time",
            " ",
        ] {
            assert!(hidden_by_publish_at(Some(hidden)), "{hidden:?}");
        }
    }

    #[test]
    fn only_text_that_is_not_a_time_is_invalid() {
        for valid in ["", "2000-01-01T00:00:00Z", "9999-12-31T00:00:00Z"] {
            assert!(!is_invalid(valid), "{valid:?}");
        }
        for invalid in ["2000-01-01", "2000-01-01T00:00:00", "soon", " "] {
            assert!(is_invalid(invalid), "{invalid:?}");
        }
    }
}
