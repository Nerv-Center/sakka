//! Content validation errors shared by source envelopes and compiler inputs.
//! Transport and persistence layers map these errors into their own responses.

/// A rejected content input, independently of any API or database transport.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceError {
    /// Invalid source structure or virtual input path.
    Invalid(String),
    /// A configured input budget was exceeded.
    Limit,
    /// A required captured source is unavailable.
    Missing(String),
}

impl std::fmt::Display for SourceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(message) | Self::Missing(message) => formatter.write_str(message),
            Self::Limit => formatter.write_str("Document input exceeds its size limit"),
        }
    }
}

impl std::error::Error for SourceError {}
