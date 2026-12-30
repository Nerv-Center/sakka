//! The identifier rule: a name safe as an unescaped CSS ID selector and as a
//! single path segment. Section IDs, style keys and content addresses all use
//! it. A content address must also not be a name Windows gives to a device: a
//! Windows host cannot hold a folder under it. The site build checks every
//! space, category, post and page address against both when it loads, so every
//! write that sets or changes an address checks them first. Callers get the
//! reason a value fails, to name it in errors. Slugs made from titles and names
//! are cut to fit with [`cut_slug`]. Content stored before these checks that
//! still breaks a rule is left out of the build and reported as an
//! [`InvalidAddress`].

/// The longest identifier, in bytes. Identifiers are ASCII, so this is also
/// the longest in characters.
pub const MAX_IDENTIFIER_LEN: usize = 96;

/// The longest name the usual file systems store, in bytes.
pub const MAX_FILE_NAME_LEN: usize = 255;

/// What a write answers for a name [`is_device_name`] refuses.
pub const RESERVED_NAME: &str = "This name is reserved";

/// Why a value is not an identifier, or not one an address may use. `Display`
/// gives the rule it broke, worded to follow a field name: "Slug must be at
/// most 96 characters".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentifierError {
    Empty,
    InvalidCharacter,
    TooLong,
    /// Only [`check_address_part`] reports this.
    Reserved,
}

impl std::fmt::Display for IdentifierError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("must not be empty"),
            Self::InvalidCharacter => {
                f.write_str("may contain only letters A-Z and a-z, digits, hyphens and underscores")
            }
            Self::TooLong => write!(f, "must be at most {MAX_IDENTIFIER_LEN} characters"),
            Self::Reserved => f.write_str("is a reserved name"),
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

/// Whether Windows opens a device under `name`, whatever folder it is in: the
/// name of a device in any case, alone or before a dot, also with spaces after
/// it. A port may have its number in superscript.
pub fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("");
    let stem = stem.trim_end_matches(' ').to_ascii_uppercase();
    let port = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || port.is_some_and(|number| {
        let mut digits = number.chars();
        matches!(
            digits.next(),
            Some('1'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}')
        ) && digits.next().is_none()
    })
}

/// Whether Windows opens something else than a file or folder called `name`: a
/// device, or the entry without the dots and spaces at the end of the name.
pub fn is_windows_alias(name: &str) -> bool {
    is_device_name(name) || name.ends_with(['.', ' '])
}

/// Whether `name` is the name of one file or folder on this host, so joining it
/// to a folder stays directly inside that folder: no separator, no `.` or `..`,
/// no colon, which Windows reads as a drive or a stream, and at most
/// [`MAX_FILE_NAME_LEN`] bytes. On Windows it is also not an alias
/// ([`is_windows_alias`]).
pub fn is_file_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name.len() <= MAX_FILE_NAME_LEN
        && !name.contains(['/', '\\', ':', '\0'])
        && !(cfg!(windows) && is_windows_alias(name))
}

/// Check a space, category, post or page name: [`check_identifier`], and not a
/// device name. Section IDs and style keys are never folders, so they keep
/// [`check_identifier`].
pub fn check_address_part(value: &str) -> Result<(), IdentifierError> {
    check_identifier(value)?;
    if is_device_name(value) {
        return Err(IdentifierError::Reserved);
    }
    Ok(())
}

/// Whether `value` passes [`check_address_part`].
pub fn valid_address_part(value: &str) -> bool {
    check_address_part(value).is_ok()
}

/// The part of a post address that breaks a rule. `Display` names the part and
/// the rule, "Category must be at most 96 characters", or is
/// [`RESERVED_NAME`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddressError {
    pub part: &'static str,
    pub error: IdentifierError,
}

impl std::fmt::Display for AddressError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.error {
            IdentifierError::Reserved => f.write_str(RESERVED_NAME),
            error => write!(f, "{} {error}", self.part),
        }
    }
}

impl std::error::Error for AddressError {}

/// Check a post address the way the site build does: space, category and
/// slug must each pass [`check_address_part`]. The first part that fails is
/// reported.
pub fn check_address(space: &str, category: &str, slug: &str) -> Result<(), AddressError> {
    for (part, value) in [("Space", space), ("Category", category), ("Slug", slug)] {
        check_address_part(value).map_err(|error| AddressError { part, error })?;
    }
    Ok(())
}

/// Whether `value` passes [`check_identifier`].
pub fn valid_identifier(value: &str) -> bool {
    check_identifier(value).is_ok()
}

/// A slug made from a title or name, cut to [`MAX_IDENTIFIER_LEN`] at the last
/// hyphen inside the limit so no word is split. A slug with no hyphen in the
/// second half of the limit is cut at the limit. Slugs within the limit come
/// back unchanged.
pub fn cut_slug(slug: &str) -> &str {
    cut_slug_to(slug, MAX_IDENTIFIER_LEN)
}

/// The slug for a title or name: slugified, then cut with [`cut_slug`].
pub fn slug_from_name(name: &str) -> String {
    cut_slug(&slug::slugify(name)).to_owned()
}

/// The slug that replaces a stored `slug` breaking the rule: cut with
/// [`cut_slug`] when every character is allowed, so its case is kept, and
/// made with [`slug_from_name`] otherwise. A device name gets a number, as an
/// address another post holds does. `None` when nothing is left.
pub fn repaired_slug(slug: &str) -> Option<String> {
    let repaired = if slug
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        cut_slug(slug).to_owned()
    } else {
        slug_from_name(slug)
    };
    if is_device_name(&repaired) {
        return Some(format!("{repaired}-2"));
    }
    (!repaired.is_empty()).then_some(repaired)
}

/// [`cut_slug`] to `limit` bytes, for a slug that needs room for a suffix.
pub fn cut_slug_to(slug: &str, limit: usize) -> &str {
    if slug.len() <= limit {
        return slug;
    }
    let mut end = limit;
    while !slug.is_char_boundary(end) {
        end -= 1;
    }
    let head = &slug[..end];
    // A hyphen just past the limit means the head already ends on a word.
    // Cutting at the last hyphen inside the limit keeps whole words, but only
    // while that keeps at least half the limit: a short first word followed by
    // one long run, as names in scripts written without spaces slugify to,
    // is cut at the limit instead.
    let words = if slug[end..].starts_with('-') {
        head
    } else {
        match head.rfind('-') {
            Some(hyphen) if hyphen >= limit / 2 => &head[..hyphen],
            _ => head,
        }
    };
    match words.trim_end_matches('-') {
        "" => head,
        cut => cut,
    }
}

/// A stored space, category or post the site build left out because its slug
/// fails [`check_address_part`].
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
    fn a_long_slug_is_repaired_by_cutting_it() {
        let long = format!("{}-{}", "a".repeat(90), "b".repeat(44));
        assert_eq!(long.len(), 135);
        assert_eq!(repaired_slug(&long).as_deref(), Some(cut_slug(&long)));
        assert_eq!(repaired_slug(&long).unwrap().len(), 90);
        let upper = "A".repeat(135);
        assert_eq!(repaired_slug(&upper), Some("A".repeat(96)));
    }

    #[test]
    fn a_slug_with_other_characters_is_slugified() {
        assert_eq!(repaired_slug("v1.0").as_deref(), Some("v1-0"));
        assert_eq!(repaired_slug("ÅNGSTRÖM").as_deref(), Some("angstrom"));
    }

    #[test]
    fn a_slug_with_nothing_to_keep_has_no_repair() {
        assert_eq!(repaired_slug("!!!"), None);
    }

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
    fn a_slug_within_the_limit_is_not_cut() {
        assert_eq!(cut_slug("my-trip"), "my-trip");
        let longest = "a".repeat(MAX_IDENTIFIER_LEN);
        assert_eq!(cut_slug(&longest), longest);
    }

    #[test]
    fn a_long_slug_is_cut_at_the_last_hyphen_within_the_limit() {
        // Sixteen words end at byte 95; the seventeenth would end at 101.
        let slug = ["words"; 19].join("-");
        assert_eq!(cut_slug(&slug), ["words"; 16].join("-"));
    }

    #[test]
    fn a_word_ending_at_the_limit_is_kept() {
        let word = "a".repeat(MAX_IDENTIFIER_LEN - 2);
        assert_eq!(cut_slug(&format!("b-{word}-c")), format!("b-{word}"));
    }

    #[test]
    fn a_slug_without_a_hyphen_inside_the_limit_is_cut_at_the_limit() {
        let slug = format!("{}-b", "a".repeat(120));
        assert_eq!(cut_slug(&slug), "a".repeat(MAX_IDENTIFIER_LEN));
    }

    #[test]
    fn a_short_first_word_is_not_all_that_is_kept() {
        let slug = format!("a-{}", "b".repeat(200));
        assert_eq!(cut_slug(&slug), format!("a-{}", "b".repeat(94)));
    }

    #[test]
    fn a_name_in_a_script_without_spaces_keeps_its_first_words() {
        let name = format!("A {}", "ภาษาไทย".repeat(30));
        let slug = slug_from_name(&name);
        // slugify gives "a-" and then "phaasaaaithy" thirty times.
        let expected = format!("a-{}", "phaasaaaithy".repeat(30));
        assert_eq!(slug, expected[..MAX_IDENTIFIER_LEN]);
    }

    #[test]
    fn a_file_name_stays_inside_its_folder() {
        for name in [
            "theme.toml",
            "a b",
            "caf\u{e9}",
            ".hidden",
            "v1..2",
            "con-2",
        ] {
            assert!(is_file_name(name), "{name:?}");
        }
        for name in ["", ".", "..", "a/b", "/a", "a\\b", "C:a", "a:b", "a\0b"] {
            assert!(!is_file_name(name), "{name:?}");
        }
        assert!(is_file_name(&"w".repeat(MAX_FILE_NAME_LEN)));
        assert!(!is_file_name(&"w".repeat(MAX_FILE_NAME_LEN + 1)));
    }

    #[test]
    fn a_name_windows_opens_as_something_else_is_a_file_name_only_elsewhere() {
        for name in [
            "CON",
            "nul.css",
            "nul .css",
            "CONIN$",
            "conout$",
            "com\u{b9}.css",
            "LPT\u{b2}",
            "style.css.",
            "style.css ",
        ] {
            assert!(is_windows_alias(name), "{name:?}");
            assert_eq!(is_file_name(name), !cfg!(windows), "{name:?}");
        }
        for name in [
            "console.css",
            "conin",
            "com\u{b9}0",
            "com\u{bc}",
            "comb.css",
        ] {
            assert!(!is_windows_alias(name), "{name:?}");
        }
    }

    #[test]
    fn a_cut_inside_a_character_moves_back_to_its_start() {
        assert_eq!(cut_slug_to(&"é".repeat(10), 5), "éé");
    }

    #[test]
    fn a_slug_of_only_hyphens_is_cut_at_the_limit() {
        assert_eq!(cut_slug(&"-".repeat(100)), "-".repeat(MAX_IDENTIFIER_LEN));
    }

    #[test]
    fn address_errors_name_the_first_part_that_fails() {
        let long = "a".repeat(MAX_IDENTIFIER_LEN + 1);
        assert_eq!(check_address("news", "general", "entry"), Ok(()));
        assert_eq!(
            check_address("news", &long, &long).unwrap_err().to_string(),
            "Category must be at most 96 characters"
        );
        assert_eq!(
            check_address("news", "general", "v1.0")
                .unwrap_err()
                .to_string(),
            "Slug may contain only letters A-Z and a-z, digits, hyphens and underscores"
        );
    }

    #[test]
    fn a_device_name_is_an_identifier_but_not_an_address() {
        for name in ["con", "Prn", "AUX", "nul", "com1", "LPT9"] {
            assert_eq!(check_identifier(name), Ok(()), "{name}");
            assert_eq!(
                check_address_part(name),
                Err(IdentifierError::Reserved),
                "{name}"
            );
            assert_eq!(
                check_address("news", name, "entry")
                    .unwrap_err()
                    .to_string(),
                "This name is reserved",
                "{name}"
            );
        }
        for name in ["console", "com", "com0", "com10", "con-2", "auxiliary"] {
            assert_eq!(check_address_part(name), Ok(()), "{name}");
        }
        assert_eq!(
            InvalidAddress::new("news/con".to_owned(), IdentifierError::Reserved).reason,
            "slug is a reserved name"
        );
    }

    #[test]
    fn a_device_name_is_repaired_with_a_number() {
        assert_eq!(repaired_slug("con").as_deref(), Some("con-2"));
        assert_eq!(repaired_slug("Aux!").as_deref(), Some("aux-2"));
    }

    #[test]
    fn errors_name_the_rule() {
        assert_eq!(
            IdentifierError::TooLong.to_string(),
            "must be at most 96 characters"
        );
    }
}
