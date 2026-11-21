//! Captured table contracts and bounded canonical CSV validation; no connection authority.
use crate::source_error::SourceError;
use serde::{Deserialize, Serialize};
/// Captured data owned by one source revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TableSnapshotV1 {
    /// Canonical lowercase hyphenated UUID.
    pub id: String,
    /// Exact canonical CSV UTF-8 bytes as a string.
    pub csv_utf8: String,
    /// Lowercase SHA-256 of the canonical CSV bytes.
    pub sha256: String,
    /// Original RFC3339 UTC capture timestamp.
    pub fetched_at: String,
}
/// A restored binding can keep data without a resolved connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum BindingResolution {
    /// The binding's connection is resolved in the current space.
    Linked,
    /// The connection is not resolved in the current space, as after a restore
    /// from an export; the captured data is kept.
    Unresolved,
}
/// Binding IDs identify resources; they never authorize access.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TableBindingV1 {
    /// Binding format version; only 1 is accepted.
    #[schemars(schema_with = "binding_version_schema")]
    pub version: u8,
    /// Canonical lowercase hyphenated UUID.
    pub id: String,
    /// Connection UUID; never an authorization token.
    pub connection_id: String,
    /// Canonical decimal i64 revision string.
    pub connection_revision: String,
    /// Whether the old connection has been resolved in the current space.
    pub resolution: BindingResolution,
    /// Immutable data captured with this binding.
    pub snapshot: TableSnapshotV1,
}
fn binding_version_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": "integer", "const": 1})
}
/// Explicit CSV source delimiter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub enum CsvDelimiter {
    /// Comma-separated values.
    #[serde(rename = ",")]
    Comma,
    /// Tab-separated values.
    #[serde(rename = "\t")]
    Tab,
}
/// Missing JSON property policy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MissingCell {
    /// A row without the column's property gets an empty cell.
    Empty,
    /// A row without the column's property fails the whole table.
    Error,
}
/// Literal JSON column pointer and display title.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JsonColumn {
    /// Literal RFC6901 pointer relative to a selected row.
    pub pointer: String,
    /// Literal authored display title.
    pub title: String,
}
/// Bounded source mapping without an expression language.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum TableMappingV1 {
    /// CSV or TSV text.
    Csv {
        /// The character between cells.
        delimiter: CsvDelimiter,
        /// Whether the first row holds column titles.
        header: bool,
    },
    /// An array of JSON values, one row each.
    Json {
        /// Literal RFC6901 pointer to the array of rows.
        #[serde(rename = "arrayPointer")]
        array_pointer: String,
        /// The cells of each row, in order.
        columns: Vec<JsonColumn>,
        /// What a row without a column's property gets.
        missing: MissingCell,
        /// Whether the table starts with a row of the column titles.
        header: bool,
    },
}
/// Canonical captured bytes plus disposable parsed string rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CanonicalTable {
    /// Exact canonical CSV UTF-8 bytes as a string.
    pub csv_utf8: String,
    /// Lowercase SHA-256 of the canonical CSV bytes.
    pub sha256: String,
    /// Disposable parsed rows; CSV remains the snapshot authority.
    pub rows: Vec<Vec<String>>,
}
/// Encode bounded string rows as comma/LF CSV with necessary RFC4180 quoting.
/// Empty data is zero bytes; one empty cell is `""` followed by LF.
pub fn canonicalize_rows(rows: &[Vec<String>]) -> Result<CanonicalTable, SourceError> {
    validate_rows(rows)?;
    // Encode only the RFC4180 syntax we emit. This also quotes a first-field
    // BOM as cell data, so it cannot be mistaken for a file encoding marker.
    let mut csv_utf8 = String::new();
    for (row_index, row) in rows.iter().enumerate() {
        for (column, cell) in row.iter().enumerate() {
            if column > 0 {
                push_csv(&mut csv_utf8, ",")?;
            }
            let quote = cell.contains([',', '"', '\r', '\n'])
                || (row.len() == 1 && cell.is_empty())
                || (row_index == 0 && column == 0 && cell.starts_with('\u{feff}'));
            if quote {
                push_csv(&mut csv_utf8, "\"")?;
                let mut remaining = cell.as_str();
                while let Some(index) = remaining.find('"') {
                    push_csv(&mut csv_utf8, &remaining[..index])?;
                    push_csv(&mut csv_utf8, "\"\"")?;
                    remaining = &remaining[index + 1..];
                }
                push_csv(&mut csv_utf8, remaining)?;
                push_csv(&mut csv_utf8, "\"")?;
            } else {
                push_csv(&mut csv_utf8, cell)?;
            }
        }
        push_csv(&mut csv_utf8, "\n")?;
    }
    Ok(CanonicalTable {
        sha256: csv_hash(&csv_utf8),
        csv_utf8,
        rows: rows.to_vec(),
    })
}
/// Parse already canonical UTF-8 CSV, rejecting alternative quoting or record separators.
pub fn parse_canonical_csv(csv: &str) -> Result<CanonicalTable, SourceError> {
    let canonical = parse_delimited_input(csv.as_bytes(), CsvDelimiter::Comma)?;
    if canonical.csv_utf8 != csv {
        return Err(invalid("CSV is not in canonical comma/LF form"));
    }
    Ok(canonical)
}
fn push_csv(csv: &mut String, part: &str) -> Result<(), SourceError> {
    if part.len() > MAX_CSV_BYTES - csv.len() {
        return Err(SourceError::Limit);
    }
    csv.push_str(part);
    Ok(())
}
/// Validate captured IDs, hashes, CSV shape and aggregate byte limits.
/// A linked ID alone never grants access to a connection or refresh operation.
pub fn validate_table_sources(sources: &[TableBindingV1]) -> Result<(), SourceError> {
    if sources.len() > 32 {
        return Err(SourceError::Limit);
    }
    let mut total = 0usize;
    for source in sources {
        total = total
            .checked_add(source.snapshot.csv_utf8.len())
            .ok_or(SourceError::Limit)?;
        if total > MAX_CSV_BYTES {
            return Err(SourceError::Limit);
        }
    }
    let mut ids = std::collections::HashSet::with_capacity(sources.len());
    for source in sources {
        if source.version != 1
            || !canonical_uuid(&source.id)
            || !canonical_uuid(&source.connection_id)
            || !canonical_uuid(&source.snapshot.id)
            || !ids.insert(source.id.as_str())
        {
            return Err(invalid("Invalid or duplicate table binding ID or version"));
        }
        let revision = source
            .connection_revision
            .parse::<i64>()
            .map_err(|_| invalid("Invalid connection revision"))?;
        if revision < 0 || revision.to_string() != source.connection_revision {
            return Err(invalid("Invalid connection revision"));
        }
        let fetched = crate::dates::parse_rfc3339(&source.snapshot.fetched_at)
            .map_err(|_| invalid("Invalid snapshot timestamp"))?;
        if fetched.offset_seconds() != 0 {
            return Err(invalid("Snapshot timestamp must use UTC"));
        }
        let canonical = parse_canonical_csv(&source.snapshot.csv_utf8)?;
        if canonical.sha256 != source.snapshot.sha256 {
            return Err(invalid("Snapshot hash does not match its CSV bytes"));
        }
    }
    Ok(())
}
/// Validate literal JSON pointers, column count and text limits without fetching data.
pub fn validate_mapping(mapping: &TableMappingV1) -> Result<(), SourceError> {
    if let TableMappingV1::Json {
        array_pointer,
        columns,
        ..
    } = mapping
    {
        validate_pointer(array_pointer)?;
        if columns.is_empty() {
            return Err(invalid("JSON mapping requires at least one column"));
        }
        if columns.len() > MAX_COLUMNS {
            return Err(SourceError::Limit);
        }
        for column in columns {
            validate_pointer(&column.pointer)?;
            if column.title.len() > MAX_CELL_BYTES {
                return Err(SourceError::Limit);
            }
        }
    }
    Ok(())
}

/// Maximum canonical CSV bytes for a snapshot or all snapshots in an envelope.
pub const MAX_CSV_BYTES: usize = 1024 * 1024;
/// Maximum rows, counting any header row.
pub const MAX_ROWS: usize = 1000;
/// Maximum cells in one row.
pub const MAX_COLUMNS: usize = 64;
/// Maximum cells across a table.
pub const MAX_CELLS: usize = 20000;
/// Maximum UTF-8 bytes of one decoded string cell.
pub const MAX_CELL_BYTES: usize = 16384;

fn invalid(message: &str) -> SourceError {
    SourceError::Invalid(message.into())
}
fn csv_hash(csv: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(csv.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
pub(crate) fn canonical_uuid(id: &str) -> bool {
    if id.len() != 36 {
        return false;
    }
    let Ok(uuid) = uuid::Uuid::parse_str(id) else {
        return false;
    };
    let mut buffer = [0; 36];
    uuid.hyphenated().encode_lower(&mut buffer) == id
}
fn validate_rows(rows: &[Vec<String>]) -> Result<(), SourceError> {
    if rows.len() > MAX_ROWS {
        return Err(SourceError::Limit);
    }
    let width = rows.first().map(Vec::len).unwrap_or(0);
    let mut total = 0usize;
    let mut cells = 0usize;
    for row in rows {
        if row.len() > MAX_COLUMNS {
            return Err(SourceError::Limit);
        }
        if row.is_empty() || row.len() != width {
            return Err(invalid("Table rows must have equal nonzero widths"));
        }
        cells += row.len();
        if cells > MAX_CELLS {
            return Err(SourceError::Limit);
        }
        for cell in row {
            if cell.len() > MAX_CELL_BYTES {
                return Err(SourceError::Limit);
            }
            total = total.checked_add(cell.len()).ok_or(SourceError::Limit)?;
            if total > MAX_CSV_BYTES {
                return Err(SourceError::Limit);
            }
        }
    }
    Ok(())
}
fn validate_pointer(pointer: &str) -> Result<(), SourceError> {
    if pointer.len() > MAX_CELL_BYTES {
        return Err(SourceError::Limit);
    }
    if pointer.is_empty() {
        return Ok(());
    }
    if !pointer.starts_with('/') || pointer.split('/').count() > 17 {
        return Err(invalid("Invalid or overly deep JSON pointer"));
    }
    let mut chars = pointer.chars();
    while let Some(char) = chars.next() {
        if char == '~' && !matches!(chars.next(), Some('0' | '1')) {
            return Err(invalid("Invalid JSON pointer escape"));
        }
    }
    Ok(())
}

/// Normalize bounded uploaded CSV/TSV to canonical string data without header inference.
pub fn parse_delimited_input(
    bytes: &[u8],
    delimiter: CsvDelimiter,
) -> Result<CanonicalTable, SourceError> {
    if bytes.len() > MAX_CSV_BYTES {
        return Err(SourceError::Limit);
    }
    std::str::from_utf8(bytes).map_err(|_| invalid("Table input is not UTF-8"))?;
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    if bytes.is_empty() {
        return canonicalize_rows(&[]);
    }
    let delimiter = match delimiter {
        CsvDelimiter::Comma => b',',
        CsvDelimiter::Tab => b'\t',
    };
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut value = Vec::new();
    let mut cells = 0usize;
    let mut state = FieldState::Start;
    let mut ended_record = false;
    let mut cursor = 0;
    while cursor < bytes.len() {
        let byte = bytes[cursor];
        ended_record = false;
        if state == FieldState::Quoted {
            if byte == b'"' {
                if bytes.get(cursor + 1) == Some(&b'"') {
                    value.push(b'"');
                    cursor += 1;
                } else {
                    state = FieldState::Closed;
                }
            } else {
                value.push(byte);
            }
        } else if byte == delimiter {
            finish_cell(&mut row, &mut value, &mut cells)?;
            state = FieldState::Start;
        } else if matches!(byte, b'\r' | b'\n') {
            finish_cell(&mut row, &mut value, &mut cells)?;
            finish_row(&mut rows, &mut row)?;
            if byte == b'\r' && bytes.get(cursor + 1) == Some(&b'\n') {
                cursor += 1;
            }
            state = FieldState::Start;
            ended_record = true;
        } else if state == FieldState::Closed {
            return Err(invalid("Unexpected text after a quoted field"));
        } else if byte == b'"' {
            if state != FieldState::Start {
                return Err(invalid("Quotes must enclose the whole field"));
            }
            state = FieldState::Quoted;
        } else {
            value.push(byte);
            state = FieldState::Plain;
        }
        if value.len() > MAX_CELL_BYTES {
            return Err(SourceError::Limit);
        }
        cursor += 1;
    }
    if state == FieldState::Quoted {
        return Err(invalid("Unterminated quoted field"));
    }
    if !ended_record {
        finish_cell(&mut row, &mut value, &mut cells)?;
        finish_row(&mut rows, &mut row)?;
    }
    canonicalize_rows(&rows)
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum FieldState {
    Start,
    Plain,
    Quoted,
    Closed,
}
fn finish_cell(
    row: &mut Vec<String>,
    value: &mut Vec<u8>,
    cells: &mut usize,
) -> Result<(), SourceError> {
    if row.len() >= MAX_COLUMNS || *cells >= MAX_CELLS {
        return Err(SourceError::Limit);
    }
    *cells += 1;
    row.push(
        String::from_utf8(std::mem::take(value)).map_err(|_| invalid("Table cell is not UTF-8"))?,
    );
    Ok(())
}
fn finish_row(rows: &mut Vec<Vec<String>>, row: &mut Vec<String>) -> Result<(), SourceError> {
    if rows.len() >= MAX_ROWS {
        return Err(SourceError::Limit);
    }
    if rows.first().is_some_and(|first| first.len() != row.len()) {
        return Err(invalid("Table rows must have equal widths"));
    }
    rows.push(std::mem::take(row));
    Ok(())
}

#[cfg(test)]
mod tests;
