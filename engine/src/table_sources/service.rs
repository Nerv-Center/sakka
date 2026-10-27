//! Fetch admission precedes network I/O, then fresh authority gates private candidate storage.
use super::{
    fetch::{FetchContext, FetchError, TableFormat},
    mapping::normalize_table,
};
use sakka_content::{
    content::table_sources::{CsvDelimiter, TableMappingV1},
    source_error::SourceError,
};
use sakka_db::{
    post_documents::DocumentActor,
    table_sources::candidates::{self, CandidateError, SnapshotCandidate, SnapshotRequest},
};
#[derive(Clone)]
pub(crate) struct SourceFetchContext {
    pub(crate) transport: FetchContext,
    pub(crate) now: fn() -> i64,
}
impl Default for SourceFetchContext {
    fn default() -> Self {
        Self {
            transport: FetchContext::default(),
            now: || chrono::Utc::now().timestamp(),
        }
    }
}
#[derive(Debug)]
pub(crate) enum SourceFetchError {
    Candidate(CandidateError),
    Source(SourceError),
    Fetch(FetchError),
}
impl std::fmt::Display for SourceFetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Candidate(e) => write!(f, "{e}"),
            Self::Source(e) => write!(f, "{e}"),
            Self::Fetch(e) => write!(f, "{e}"),
        }
    }
}
impl std::error::Error for SourceFetchError {}
impl From<CandidateError> for SourceFetchError {
    fn from(e: CandidateError) -> Self {
        Self::Candidate(e)
    }
}
impl From<SourceError> for SourceFetchError {
    fn from(e: SourceError) -> Self {
        Self::Source(e)
    }
}
impl From<FetchError> for SourceFetchError {
    fn from(e: FetchError) -> Self {
        Self::Fetch(e)
    }
}
pub(crate) async fn fetch_snapshot(
    context: &SourceFetchContext,
    pool: &sakka_db::Pool,
    actor: &DocumentActor,
    space: &str,
    connection: &str,
    request: SnapshotRequest,
) -> Result<SnapshotCandidate, SourceFetchError> {
    let prepared = candidates::prepare_snapshot(
        pool,
        actor.user_id,
        space,
        connection,
        request,
        (context.now)(),
    )
    .await?;
    let mapping = &prepared.config().mapping;
    let format = match mapping {
        TableMappingV1::Csv {
            delimiter: CsvDelimiter::Comma,
            ..
        } => TableFormat::Csv,
        TableMappingV1::Csv {
            delimiter: CsvDelimiter::Tab,
            ..
        } => TableFormat::Tsv,
        TableMappingV1::Json { .. } => TableFormat::Json,
    };
    let bytes =
        super::fetch::download_table(&context.transport, &prepared.config().endpoint, format)
            .await?;
    let table = normalize_table(&bytes, mapping)?;
    Ok(candidates::issue_snapshot(
        pool,
        actor.user_id,
        space,
        prepared,
        &table,
        (context.now)(),
    )
    .await?)
}

#[cfg(test)]
mod tests;
