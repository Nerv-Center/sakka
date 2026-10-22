//! Space visibility as one closed set of values, and the two rules every reader
//! applies to it.
//!
//! Readers decide through [`SpaceVisibility::is_listed`] and
//! [`SpaceVisibility::is_readable_without_role`], so the built site, the
//! listings and the API gates cannot disagree about which spaces are public.
//!
//! Stored values (`_space.toml` and the spaces table) are read with
//! [`SpaceVisibility::from_stored`]: case does not matter, and an empty or
//! unknown value reads as private, so a typo never publishes a space. Write
//! paths use [`SpaceVisibility::parse`], which accepts only the exact
//! lowercase names. These are the same reading rules as
//! [`super::post_visibility::PostVisibility`]; the two stay separate types so
//! a post's visibility cannot be given where a space's is meant.

use serde::{Deserialize, Deserializer, Serialize};

/// Who can read a space. `public` spaces are listed and readable by anyone,
/// `unlisted` spaces are readable by anyone with the address but left out of
/// directories, feeds and search, and `private` spaces need a role in the
/// space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SpaceVisibility {
    #[default]
    Public,
    Unlisted,
    Private,
}

impl SpaceVisibility {
    pub const ALL: [Self; 3] = [Self::Public, Self::Unlisted, Self::Private];

    /// The lowercase name stored in `_space.toml`, the spaces table and API
    /// responses.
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

    /// [`Self::from_stored`] for a value read from `source`, warning on stderr,
    /// naming the source, when the value is none of the three.
    pub fn from_stored_in(value: &str, source: &dyn std::fmt::Display) -> Self {
        Self::recognize(value).unwrap_or_else(|| {
            eprintln!(
                "  warning: {source}: visibility {value:?} is not public, unlisted or private; treating the space as private"
            );
            Self::Private
        })
    }

    /// Serde `deserialize_with` for stored values; see [`Self::from_stored`].
    pub fn deserialize_stored<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Ok(Self::from_stored(&value))
    }

    /// Whether directories, feeds, the sitemap, search and other spaces'
    /// listings may show the space. Only public spaces.
    pub fn is_listed(self) -> bool {
        self == Self::Public
    }

    /// Whether anyone can read the space without a role in it. Public and
    /// unlisted spaces; the public build gives these spaces pages.
    pub fn is_readable_without_role(self) -> bool {
        matches!(self, Self::Public | Self::Unlisted)
    }
}

impl std::fmt::Display for SpaceVisibility {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A requested space visibility that is not exactly `public`, `unlisted` or
/// `private`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownSpaceVisibility;

impl std::fmt::Display for UnknownSpaceVisibility {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Space visibility must be public, unlisted or private")
    }
}

impl std::error::Error for UnknownSpaceVisibility {}

/// Write paths parse with this: exactly the lowercase names, as
/// [`SpaceVisibility::parse`].
impl std::str::FromStr for SpaceVisibility {
    type Err = UnknownSpaceVisibility;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value).ok_or(UnknownSpaceVisibility)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_paths_accept_only_the_exact_names() {
        for visibility in SpaceVisibility::ALL {
            assert_eq!(
                SpaceVisibility::parse(visibility.as_str()),
                Some(visibility)
            );
        }
        for value in ["", "Private", "PUBLIC", "members", " public"] {
            assert_eq!(SpaceVisibility::parse(value), None, "{value:?}");
            assert_eq!(
                value.parse::<SpaceVisibility>(),
                Err(UnknownSpaceVisibility),
                "{value:?}"
            );
        }
        assert_eq!("unlisted".parse(), Ok(SpaceVisibility::Unlisted));
    }

    #[test]
    fn stored_values_ignore_case_and_fail_closed() {
        for (stored, expected) in [
            ("public", SpaceVisibility::Public),
            ("Public", SpaceVisibility::Public),
            ("UNLISTED", SpaceVisibility::Unlisted),
            ("Private", SpaceVisibility::Private),
            ("", SpaceVisibility::Private),
            ("members", SpaceVisibility::Private),
            (" public", SpaceVisibility::Private),
        ] {
            assert_eq!(SpaceVisibility::from_stored(stored), expected, "{stored:?}");
        }
        assert_eq!(SpaceVisibility::recognize("members"), None);
    }

    #[test]
    fn only_public_spaces_are_listed() {
        assert!(SpaceVisibility::Public.is_listed());
        assert!(!SpaceVisibility::Unlisted.is_listed());
        assert!(!SpaceVisibility::Private.is_listed());
    }

    #[test]
    fn public_and_unlisted_spaces_are_readable_without_a_role() {
        assert!(SpaceVisibility::Public.is_readable_without_role());
        assert!(SpaceVisibility::Unlisted.is_readable_without_role());
        assert!(!SpaceVisibility::Private.is_readable_without_role());
    }

    #[test]
    fn serializes_as_the_lowercase_name() {
        for visibility in SpaceVisibility::ALL {
            assert_eq!(
                serde_json::to_value(visibility).unwrap(),
                visibility.as_str()
            );
            assert_eq!(visibility.to_string(), visibility.as_str());
        }
    }
}
