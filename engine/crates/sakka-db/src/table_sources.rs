//! Space-scoped, immutable table source configuration revisions.
//! Every operation checks current database membership; IDs never grant access.
//! Endpoint policy and network access belong to the engine, not this store.

use sakka_content::content::table_sources::TableMappingV1;

mod connections;
pub use connections::{create, disable, get, get_revision, list, update};

/// Storage failures retain their classification without exposing database details.
#[derive(Debug)]
pub enum ConnectionError {
    /// The credential this request presented is no longer active.
    CredentialRevoked,
    /// The actor has no current required role in this space.
    Denied,
    /// No connection or revision exists in the supplied space.
    Missing,
    /// The submitted revision or identity is no longer available.
    Conflict,
    /// Configuration text or mapping is invalid.
    Invalid(&'static str),
    /// A configured input or revision counter limit was reached.
    Limit,
    /// Underlying storage failure, for trusted diagnostics only.
    Storage(anyhow::Error),
}
impl std::fmt::Display for ConnectionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::CredentialRevoked => "Credential is no longer valid",
            Self::Denied => "Table source access denied",
            Self::Missing => "Table source not found",
            Self::Conflict => "Table source changed",
            Self::Invalid(message) => message,
            Self::Limit => "Table source limit exceeded",
            Self::Storage(_) => "Table source storage failed",
        })
    }
}
impl std::error::Error for ConnectionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Storage(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}
impl From<sqlx::Error> for ConnectionError {
    fn from(error: sqlx::Error) -> Self {
        Self::Storage(error.into())
    }
}
impl From<crate::grant_authority::GrantError> for ConnectionError {
    fn from(error: crate::grant_authority::GrantError) -> Self {
        use crate::grant_authority::GrantError;
        match error {
            GrantError::CredentialRevoked => Self::CredentialRevoked,
            GrantError::Hidden => Self::Missing,
            GrantError::Denied => Self::Denied,
            GrantError::Storage(error) => Self::Storage(error),
        }
    }
}
/// Connection metadata safe to map explicitly into a scoped API response.
#[derive(Clone, Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct ConnectionSummary {
    /// Canonical connection UUID.
    pub id: String,
    /// Current owning space.
    pub space_slug: String,
    /// Administrator-authored display label.
    pub label: String,
    /// Current immutable configuration revision.
    pub current_revision: i64,
    /// Disabled connections retain their history but cannot fetch snapshots.
    pub disabled: bool,
}
/// Internal configuration for an authorized fetch or administrator operation.
/// Intentionally not serializable; endpoints need an explicit API projection.
#[derive(Clone, PartialEq, Eq)]
pub struct ConnectionConfig {
    /// Current connection metadata, even when reading an older revision.
    pub connection: ConnectionSummary,
    /// The particular immutable configuration selected by this result.
    pub revision: i64,
    /// Engine-validated endpoint; never use without the engine's current policy checks.
    pub endpoint: String,
    /// Literal content-owned mapping configuration.
    pub mapping: TableMappingV1,
    /// Original revision creation time in Unix seconds.
    pub created_at: i64,
}
impl std::fmt::Debug for ConnectionConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ConnectionConfig")
            .field("connection", &self.connection)
            .field("revision", &self.revision)
            .field("created_at", &self.created_at)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod candidate_tests;
pub mod candidates;
