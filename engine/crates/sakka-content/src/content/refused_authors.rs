//! Posts whose stored author may no longer publish them.
//!
//! A publication time that was settled while the author could still publish
//! stays in force, so each address carries the second up to which times are
//! settled. The rule is that of the SQL in sakka-db's `reach::refused_schedule`,
//! for callers that read the time from a post's source.

use crate::content::published_inputs::PostLocation;
use crate::dates;
use std::collections::BTreeMap;

/// The addresses of refused authors' posts, each with the Unix second up to
/// which its publication time is settled, or `None` when no time is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RefusedAuthors(BTreeMap<PostLocation, Option<i64>>);

impl RefusedAuthors {
    /// Whether the publication time `publish_at` in the source of the post at
    /// `location` does not publish it.
    pub fn refuses(&self, location: &PostLocation, publish_at: Option<&str>) -> bool {
        let Some(time) = publish_at.filter(|time| !time.is_empty()) else {
            return false;
        };
        self.0.get(location).is_some_and(|through| {
            !through.is_some_and(|through| {
                dates::parse_rfc3339(time).is_ok_and(|time| time.unix_parts() <= (through, 0))
            })
        })
    }

    /// The refused addresses, in order.
    pub fn locations(&self) -> impl Iterator<Item = &PostLocation> {
        self.0.keys()
    }
}

impl FromIterator<(PostLocation, Option<i64>)> for RefusedAuthors {
    fn from_iter<T: IntoIterator<Item = (PostLocation, Option<i64>)>>(posts: T) -> Self {
        Self(posts.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_refused_unless_it_was_settled() {
        let post = |slug: &str| PostLocation {
            space: "desk".into(),
            category: "general".into(),
            slug: slug.into(),
        };
        let refused: RefusedAuthors = [(post("open"), None), (post("settled"), Some(1_000))]
            .into_iter()
            .collect();
        let (at, after) = ("1970-01-01T00:16:40Z", "1970-01-01T00:16:40.5Z");
        for (slug, time, expected) in [
            ("open", Some(at), true),
            ("open", Some(""), false),
            ("open", None, false),
            ("settled", Some(at), false),
            ("settled", Some(after), true),
            ("settled", Some("not a time"), true),
            ("other", Some(at), false),
        ] {
            assert_eq!(
                refused.refuses(&post(slug), time),
                expected,
                "{slug} {time:?}"
            );
        }
    }
}
