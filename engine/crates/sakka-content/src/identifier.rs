//! The identifier rule: a name safe as an unescaped CSS ID selector and as a
//! single path segment. Section IDs, style keys and content addresses all use
//! it. The site build checks every space, category, post and page address
//! against it when it loads, so every write that sets or changes an address
//! checks it first. Callers get the reason a value fails, to name it in errors.
//! Content stored before these checks that still breaks the rule is left out
//! of the build and reported as an [`InvalidAddress`].

/// The longest identifier, in bytes. Identifiers are ASCII, so this is also
/// the longest in characters.
pub const MAX_IDENTIFIER_LEN: usize = 96;

/// Why a value is not an identifier. `Display` gives the rule it broke, worded
/// to follow a field name: "Slug must be at most 96 characters".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentifierError {
    Empty,
    InvalidCharacter,
    TooLong,
}

impl std::fmt::Display for IdentifierError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("must not be empty"),
            Self::InvalidCharacter => {
                f.write_str("may contain only letters A-Z and a-z, digits, hyphens and underscores")
            }
            Self::TooLong => write!(f, "must be at most {MAX_IDENTIFIER_LEN} characters"),
        }
    }
}

impl std::error::Error for IdentifierError {}

/// Check `value` against the identifier rule. Characters are checked before
/// length, so a value with a non-ASCII letter is reported for that letter
/// rather than for a byte count the writer cannot see.
pub fn check_identifier(value: &str) -> Result<(), IdentifierError> {
    if value.is_empty() {
        return Err(IdentifierError::Empty);
    }
    if !value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(IdentifierError::InvalidCharacter);
    }
    if value.len() > MAX_IDENTIFIER_LEN {
        return Err(IdentifierError::TooLong);
    }
    Ok(())
}

/// Whether `value` passes [`check_identifier`].
pub fn valid_identifier(value: &str) -> bool {
    check_identifier(value).is_ok()
}

/// A stored space, category or post the site build left out because its slug
/// breaks the identifier rule.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct InvalidAddress {
    /// The address as stored: `space`, `space/category` or
    /// `space/category/slug`.
    pub address: String,
    /// The rule its slug breaks, such as "slug must be at most 96 characters".
    pub reason: String,
}

impl InvalidAddress {
    pub fn new(address: String, error: IdentifierError) -> Self {
        Self {
            address,
            reason: format!("slug {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_longest_identifier() {
        assert_eq!(check_identifier(&"a".repeat(MAX_IDENTIFIER_LEN)), Ok(()));
        assert_eq!(check_identifier("Release_notes-2"), Ok(()));
    }

    #[test]
    fn refuses_one_byte_over_the_limit() {
        assert_eq!(
            check_identifier(&"a".repeat(MAX_IDENTIFIER_LEN + 1)),
            Err(IdentifierError::TooLong)
        );
    }

    #[test]
    fn refuses_empty_values_and_other_characters() {
        assert_eq!(check_identifier(""), Err(IdentifierError::Empty));
        for value in ["v1.0", "my post", "café", "a/b", "a\\b", ".."] {
            assert_eq!(
                check_identifier(value),
                Err(IdentifierError::InvalidCharacter),
                "{value}"
            );
        }
    }

    #[test]
    fn reports_characters_before_length() {
        assert_eq!(
            check_identifier(&"é".repeat(MAX_IDENTIFIER_LEN)),
            Err(IdentifierError::InvalidCharacter)
        );
    }

    #[test]
    fn errors_name_the_rule() {
        assert_eq!(
            IdentifierError::TooLong.to_string(),
            "must be at most 96 characters"
        );
    }
}
