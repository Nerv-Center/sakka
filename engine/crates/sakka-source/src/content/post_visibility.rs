//! Post visibility as one closed set of values, and the two rules every reader
//! applies to it.
//!
//! Readers decide through [`PostVisibility::is_listed`] and
//! [`PostVisibility::is_readable_without_grant`], so listings and access
//! checks cannot disagree about which posts are public.
//!
//! Stored values (frontmatter and the posts index) are read with
//! [`PostVisibility::from_stored`]: case does not matter, and an empty or
//! unknown value reads as private, so a typo or a cleared field never makes a
//! post public. Write paths use [`PostVisibility::parse`], which accepts only
//! the exact lowercase names. The type has no `Deserialize` impl of its own,
//! so every deserialized field has to choose one of the two.

use serde::{Deserialize, Deserializer, Serialize};

/// Who can read a post.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PostVisibility {
    /// Listed, and readable by anyone who can read the post's space.
    #[default]
    Public,
    /// Readable by anyone who can read the post's space, but left out of listings.
    Unlisted,
    /// Readable only with a grant, a share or a share link.
    Private,
}

impl PostVisibility {
    /// Every visibility, from the most open to the most closed.
    pub const ALL: [Self; 3] = [Self::Public, Self::Unlisted, Self::Private];

    /// The one of both that fewer people can read.
    pub fn narrower(self, other: Self) -> Self {
        let closedness = |value| match value {
            Self::Public => 0,
            Self::Unlisted => 1,
            Self::Private => 2,
        };
        if closedness(other) > closedness(self) {
            other
        } else {
            self
        }
    }

    /// The lowercase name stored in files, the posts index and API responses.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Unlisted => "unlisted",
            Self::Private => "private",
        }
    }

    /// The visibility a write path accepts: exactly `public`, `unlisted` or
    /// `private`.
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.as_str() == value)
    }

    /// The visibility a stored value names, ignoring case, or `None` when it
    /// names none of the three.
    pub fn recognize(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|v| v.as_str().eq_ignore_ascii_case(value))
    }

    /// Read a stored value. Empty and unknown values read as private.
    pub fn from_stored(value: &str) -> Self {
        Self::recognize(value).unwrap_or(Self::Private)
    }

    /// Serde `deserialize_with` for stored values; see [`Self::from_stored`].
    pub fn deserialize_stored<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Ok(Self::from_stored(&value))
    }

    /// Whether listings may show the post: feeds, archives, tag pages, the
    /// sitemap, search and the public post lists. Only public posts.
    pub fn is_listed(self) -> bool {
        self == Self::Public
    }

    /// Whether anyone who can read the post's space can read the post, with
    /// no grant, share or share link. Public and unlisted posts; the public
    /// build gives these posts a page.
    pub fn is_readable_without_grant(self) -> bool {
        matches!(self, Self::Public | Self::Unlisted)
    }
}

impl std::fmt::Display for PostVisibility {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_paths_accept_only_the_exact_names() {
        assert_eq!(
            PostVisibility::parse("public"),
            Some(PostVisibility::Public)
        );
        assert_eq!(
            PostVisibility::parse("unlisted"),
            Some(PostVisibility::Unlisted)
        );
        assert_eq!(
            PostVisibility::parse("private"),
            Some(PostVisibility::Private)
        );
        for value in ["", "Private", "PUBLIC", "members", " public"] {
            assert_eq!(PostVisibility::parse(value), None, "{value:?}");
        }
    }

    #[test]
    fn stored_values_ignore_case_and_fail_closed() {
        for (stored, expected) in [
            ("public", PostVisibility::Public),
            ("Public", PostVisibility::Public),
            ("UNLISTED", PostVisibility::Unlisted),
            ("Private", PostVisibility::Private),
            ("", PostVisibility::Private),
            ("members", PostVisibility::Private),
            (" public", PostVisibility::Private),
        ] {
            assert_eq!(PostVisibility::from_stored(stored), expected, "{stored:?}");
        }
        assert_eq!(PostVisibility::recognize("members"), None);
        assert_eq!(PostVisibility::recognize(""), None);
    }

    #[test]
    fn the_narrower_visibility_does_not_depend_on_the_order() {
        use PostVisibility::{Private, Public, Unlisted};
        for (a, b, expected) in [
            (Public, Public, Public),
            (Public, Unlisted, Unlisted),
            (Public, Private, Private),
            (Unlisted, Private, Private),
        ] {
            assert_eq!(a.narrower(b), expected);
            assert_eq!(b.narrower(a), expected);
        }
    }

    #[test]
    fn only_public_posts_are_listed() {
        assert!(PostVisibility::Public.is_listed());
        assert!(!PostVisibility::Unlisted.is_listed());
        assert!(!PostVisibility::Private.is_listed());
    }

    #[test]
    fn public_and_unlisted_posts_are_readable_without_a_grant() {
        assert!(PostVisibility::Public.is_readable_without_grant());
        assert!(PostVisibility::Unlisted.is_readable_without_grant());
        assert!(!PostVisibility::Private.is_readable_without_grant());
    }

    #[test]
    fn serializes_as_the_lowercase_name() {
        for visibility in PostVisibility::ALL {
            assert_eq!(
                serde_json::to_value(visibility).unwrap(),
                visibility.as_str()
            );
            assert_eq!(visibility.to_string(), visibility.as_str());
        }
    }
}
