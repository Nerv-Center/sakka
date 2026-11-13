//! Lossless complete authoring envelopes; only changed known values are patched.
//! Bodies are bounded to 4 MiB and complete envelopes to 8 MiB.
use crate::compiler::virtual_inputs::DocumentCompileInput;
use crate::content::table_sources::TableBindingV1;
use crate::source_error::SourceError;
use serde::{Deserialize, Serialize};
/// Exact prefix and body separator used as an update base.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DraftFrontmatter {
    /// Exact original prefix through the closing delimiter.
    pub raw: String,
    /// Exactly one delimiter EOL; additional newlines belong to the body.
    pub body_separator: String,
}
/// Editable semantic fields matching the browser contract.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostEditableMetadata {
    /// Literal authored display title.
    pub title: String,
    /// Authored tags.
    pub tags: Vec<String>,
    /// Authored summary; an absent stored value reads as empty.
    pub summary: String,
    /// Authored public credit.
    pub byline: String,
    /// Whether this revision is an unpublished draft.
    pub draft: bool,
    /// Authored date string.
    pub date: String,
    /// Optional scheduled publication timestamp.
    pub publish_at: Option<String>,
    /// Public, unlisted or private; stored unknown values read as private.
    pub visibility: String,
    /// Whether the post is pinned in listings.
    pub sticky: bool,
    /// Optional parent category.
    pub parent_category: Option<String>,
    /// Optional parent slug, including the legacy parent alias.
    pub parent_slug: Option<String>,
    /// Optional authored content license.
    pub license: Option<String>,
    /// Optional cover image filename.
    pub cover: Option<String>,
}
impl PostEditableMetadata {
    /// The editable fields of parsed frontmatter, as `parse` reads them.
    pub fn from_frontmatter(metadata: &crate::content::frontmatter::Frontmatter) -> Self {
        Self {
            title: metadata.title.clone(),
            tags: metadata.tags.clone(),
            summary: metadata.summary.clone().unwrap_or_default(),
            byline: metadata.byline.clone().unwrap_or_default(),
            draft: metadata.draft,
            date: metadata.date.clone(),
            publish_at: metadata.publish_at.clone(),
            visibility: metadata.visibility.as_str().into(),
            sticky: metadata.sticky,
            parent_category: metadata.parent_category.clone(),
            parent_slug: metadata.parent_slug.clone(),
            license: metadata.license.clone(),
            cover: metadata.cover.clone(),
        }
    }
}
/// One coherent body, metadata and captured-data revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentDraft {
    /// Original frontmatter used as the update base.
    pub frontmatter: DraftFrontmatter,
    /// Editable semantic fields derived from the prefix.
    pub metadata: PostEditableMetadata,
    /// Exact raw Typst body.
    pub body: String,
    /// Bindings captured in this same source revision.
    pub table_sources: Vec<TableBindingV1>,
}
/// Immutable validated complete source.
#[derive(Clone, Debug)]
pub struct SourceEnvelope {
    raw: String,
    draft: DocumentDraft,
    header: std::ops::Range<usize>,
    content_type: String,
}
impl PartialEq for SourceEnvelope {
    fn eq(&self, other: &Self) -> bool {
        self.raw == other.raw
    }
}
impl Eq for SourceEnvelope {}
impl SourceEnvelope {
    /// Validate a complete draft, creating a minimal header only for a new blank base.
    pub fn from_draft(document: &DocumentDraft) -> Result<Self, SourceError> {
        let envelope = if document.frontmatter.raw.is_empty() {
            if !document.frontmatter.body_separator.is_empty() {
                return Err(invalid("New header separator must be empty"));
            }
            Self::parse("---\ntitle = \"\"\ndate = \"\"\n---\n".into())?
        } else {
            Self::parse(format!(
                "{}{}{}",
                document.frontmatter.raw, document.frontmatter.body_separator, document.body
            ))?
        };
        let mut draft = document.clone();
        if document.frontmatter.raw.is_empty() {
            draft.frontmatter = envelope.draft.frontmatter.clone();
        }
        envelope.apply(&draft)
    }
    /// Parse a complete file without repairing or normalizing any original bytes.
    pub fn parse(raw: String) -> Result<Self, SourceError> {
        if raw.len() > MAX_ENVELOPE_BYTES {
            return Err(SourceError::Limit);
        }
        let (header, prefix_end, body_start) = split_envelope(&raw)?;
        let header_text = &raw[header.clone()];
        toml_edit::Document::parse(header_text).map_err(|_| invalid("Invalid TOML frontmatter"))?;
        let metadata: crate::content::frontmatter::Frontmatter =
            toml::from_str(header_text).map_err(|_| invalid("Invalid post frontmatter"))?;
        #[derive(Deserialize)]
        struct Sources {
            #[serde(default)]
            table_sources: Vec<TableBindingV1>,
        }
        let sources: Sources =
            toml::from_str(header_text).map_err(|_| invalid("Invalid table source frontmatter"))?;
        crate::content::table_sources::validate_table_sources(&sources.table_sources)?;
        if raw.len() - body_start > MAX_BODY_BYTES {
            return Err(SourceError::Limit);
        }
        let draft = DocumentDraft {
            frontmatter: DraftFrontmatter {
                raw: raw[..prefix_end].into(),
                body_separator: raw[prefix_end..body_start].into(),
            },
            metadata: PostEditableMetadata::from_frontmatter(&metadata),
            body: raw[body_start..].into(),
            table_sources: sources.table_sources,
        };
        Ok(Self {
            raw,
            draft,
            header,
            content_type: metadata.content_type,
        })
    }
    /// Read semantic frontmatter from the validated header range, without
    /// reparsing delimiters or copying the exact body.
    pub fn frontmatter(&self) -> Result<crate::content::frontmatter::Frontmatter, SourceError> {
        toml::from_str(&self.raw[self.header.clone()])
            .map_err(|_| invalid("Invalid post frontmatter"))
    }
    /// Borrow the exact body without copying the surrounding source envelope.
    pub fn body(&self) -> &str {
        &self.draft.body
    }
    /// Borrow captured bindings validated from this same source envelope.
    pub fn table_sources(&self) -> &[TableBindingV1] {
        &self.draft.table_sources
    }
    /// Borrow the authored content type, including its established default.
    pub fn content_type(&self) -> &str {
        &self.content_type
    }
    /// Borrow editable metadata without copying the body or captured table data.
    pub fn metadata(&self) -> &PostEditableMetadata {
        &self.draft.metadata
    }
    /// Return an editable snapshot containing the exact expected header base.
    pub fn draft(&self) -> DocumentDraft {
        self.draft.clone()
    }
    /// Patch changed known values only; reject a stale or replaced frontmatter base.
    pub fn apply(&self, document: &DocumentDraft) -> Result<Self, SourceError> {
        if document.frontmatter != self.draft.frontmatter {
            return Err(invalid("Frontmatter base does not match the source"));
        }
        if document.body.len() > MAX_BODY_BYTES {
            return Err(SourceError::Limit);
        }
        crate::content::table_sources::validate_table_sources(&document.table_sources)?;
        if crate::content::post_visibility::PostVisibility::parse(&document.metadata.visibility)
            .is_none()
        {
            return Err(invalid("Invalid post visibility"));
        }
        if document == &self.draft {
            return Ok(self.clone());
        }
        let original = &self.raw[self.header.clone()];
        let parsed = toml_edit::Document::parse(original)
            .map_err(|_| invalid("Invalid TOML frontmatter"))?;
        let mut patches: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        let mut inserted = String::new();
        let ending = if self.raw[..self.header.start].ends_with("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        for (key, value) in metadata_changes(&self.draft.metadata, &document.metadata) {
            // Retain the historical spelling when editing the legacy parent alias.
            let key = if key == "parent_slug"
                && !parsed.contains_key(key)
                && parsed.contains_key("parent")
            {
                "parent"
            } else {
                key
            };
            patch_root_value(&parsed, key, value, ending, &mut patches, &mut inserted)?;
        }
        if document.table_sources != self.draft.table_sources {
            let json = serde_json::to_value(&document.table_sources)
                .map_err(|_| invalid("Invalid table sources"))?;
            patch_root_value(
                &parsed,
                "table_sources",
                Some(json_to_toml(json)?),
                ending,
                &mut patches,
                &mut inserted,
            )?;
        }
        let mut header = original.to_owned();
        patches.sort_by(|left, right| right.0.start.cmp(&left.0.start));
        let mut previous_start = original.len();
        for (range, _) in &patches {
            if range.start > range.end
                || range.end > previous_start
                || !original.is_char_boundary(range.start)
                || !original.is_char_boundary(range.end)
            {
                return Err(invalid("Invalid or overlapping source spans"));
            }
            previous_start = range.start;
        }
        for (range, replacement) in patches {
            header.replace_range(range, &replacement);
        }
        // At EOF a first body needs a delimiter separator. A bare CR followed
        // by a newly leading LF also needs an explicit CRLF separator so that
        // the body's LF cannot be consumed as part of the boundary.
        let separator = if document.frontmatter.body_separator.is_empty()
            && !document.body.is_empty()
        {
            ending
        } else if document.frontmatter.body_separator == "\r" && document.body.starts_with('\n') {
            "\r\n"
        } else {
            &document.frontmatter.body_separator
        };
        let prefix = &self.raw[..self.header.start];
        let closing = &self.raw[self.header.end..self.draft.frontmatter.raw.len()];
        let size = prefix
            .len()
            .checked_add(inserted.len())
            .and_then(|n| n.checked_add(header.len()))
            .and_then(|n| n.checked_add(closing.len()))
            .and_then(|n| n.checked_add(separator.len()))
            .and_then(|n| n.checked_add(document.body.len()))
            .ok_or(SourceError::Limit)?;
        if size > MAX_ENVELOPE_BYTES {
            return Err(SourceError::Limit);
        }
        let mut raw = String::with_capacity(size);
        for part in [
            prefix,
            &inserted,
            &header,
            closing,
            separator,
            &document.body,
        ] {
            raw.push_str(part);
        }
        let updated = Self::parse(raw)?;
        if updated.draft.metadata != document.metadata
            || updated.draft.table_sources != document.table_sources
            || updated.draft.body != document.body
        {
            return Err(invalid(
                "Source update did not preserve the requested document",
            ));
        }
        Ok(updated)
    }
    /// Remove named root assignments, including their comments and line endings.
    pub fn without_root_keys(&self, keys: &[&str]) -> Result<Self, SourceError> {
        let original = &self.raw[self.header.clone()];
        let parsed = toml_edit::Document::parse(original)
            .map_err(|_| invalid("Invalid TOML frontmatter"))?;
        let mut ranges = Vec::new();
        for key in keys {
            if let Some((key, item)) = parsed.get_key_value(key) {
                let value = item
                    .as_value()
                    .ok_or_else(|| invalid("Root key has an unsupported TOML layout"))?;
                ranges.push(root_key_line(original, key, value)?);
            }
        }
        ranges.sort_by_key(|range| range.start);
        ranges.dedup();
        let mut raw = self.raw.clone();
        for range in ranges.into_iter().rev() {
            raw.replace_range(
                self.header.start + range.start..self.header.start + range.end,
                "",
            );
        }
        Self::parse(raw)
    }
    /// Exact complete source file, including original delimiters and separators.
    pub fn raw(&self) -> &str {
        &self.raw
    }
}

/// Assemble body and cached CSV from this same immutable revision.
/// An unresolved connection still supplies its historical cache, never refresh authority.
pub fn compile_inputs(envelope: &SourceEnvelope) -> Result<DocumentCompileInput, SourceError> {
    use crate::compiler::virtual_inputs::{VirtualDataFile, validate_virtual_data};
    let data: Vec<_> = envelope
        .draft
        .table_sources
        .iter()
        .map(|binding| VirtualDataFile {
            path: format!("/sakka-data/{}.csv", binding.id),
            bytes: binding.snapshot.csv_utf8.as_bytes().to_vec(),
        })
        .collect();
    validate_virtual_data(&data)?;
    Ok(DocumentCompileInput {
        body: envelope.draft.body.clone(),
        modules: vec![],
        data,
        spoiler_labels_json: crate::compiler::typst_compiler::default_spoiler_labels_json(),
        media_base: "/media".into(),
    })
}

const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;
const MAX_ENVELOPE_BYTES: usize = 8 * 1024 * 1024;
fn invalid(message: &str) -> SourceError {
    SourceError::Invalid(message.into())
}

fn metadata_changes(
    old: &PostEditableMetadata,
    new: &PostEditableMetadata,
) -> Vec<(&'static str, Option<toml_edit::Value>)> {
    let mut changes = Vec::new();
    macro_rules! field {
        ($name:ident) => {
            if old.$name != new.$name {
                changes.push((
                    stringify!($name),
                    Some(toml_edit::Value::from(new.$name.clone())),
                ));
            }
        };
    }
    macro_rules! optional {
        ($name:ident) => {
            if old.$name != new.$name {
                changes.push((
                    stringify!($name),
                    new.$name.clone().map(toml_edit::Value::from),
                ));
            }
        };
    }
    field!(title);
    field!(summary);
    field!(byline);
    field!(draft);
    field!(date);
    field!(visibility);
    field!(sticky);
    optional!(publish_at);
    optional!(parent_category);
    optional!(parent_slug);
    optional!(license);
    optional!(cover);
    if old.tags != new.tags {
        let array: toml_edit::Array = new.tags.iter().cloned().collect();
        changes.push(("tags", Some(toml_edit::Value::Array(array))));
    }
    changes
}

fn patch_root_value(
    parsed: &toml_edit::Document<&str>,
    key: &str,
    value: Option<toml_edit::Value>,
    ending: &str,
    patches: &mut Vec<(std::ops::Range<usize>, String)>,
    inserted: &mut String,
) -> Result<(), SourceError> {
    if let Some((parsed_key, item)) = parsed.get_key_value(key) {
        if let Some(old) = item.as_value() {
            let span = old
                .span()
                .ok_or_else(|| invalid("Missing source value span"))?;
            if let Some(value) = value {
                patches.push((span, value.to_string()));
            } else {
                patches.push((root_key_line(parsed.raw(), parsed_key, old)?, String::new()));
            }
        } else if key == "table_sources" && item.is_array_of_tables() {
            collect_table_removals(item, patches)?;
            if let Some(value) = value {
                inserted.push_str(&format!("{key} = {value}{ending}"));
            }
        } else {
            return Err(invalid("Known metadata key has an unsupported TOML layout"));
        }
    } else if let Some(value) = value {
        inserted.push_str(&format!("{key} = {value}{ending}"));
    }
    Ok(())
}

fn root_key_line(
    original: &str,
    key: &toml_edit::Key,
    value: &toml_edit::Value,
) -> Result<std::ops::Range<usize>, SourceError> {
    let key = key
        .span()
        .ok_or_else(|| invalid("Missing source key span"))?;
    let value = value
        .span()
        .ok_or_else(|| invalid("Missing source value span"))?;
    let start = original[..key.start]
        .rfind(['\r', '\n'])
        .map_or(0, |at| at + 1);
    let (_, end) = line_end(original, value.end);
    Ok(start..end)
}

fn collect_table_removals(
    item: &toml_edit::Item,
    patches: &mut Vec<(std::ops::Range<usize>, String)>,
) -> Result<(), SourceError> {
    if let Some(array) = item.as_array_of_tables() {
        for table in array.iter() {
            collect_table_contents(table, patches)?;
        }
    } else if let Some(table) = item.as_table() {
        collect_table_contents(table, patches)?;
    }
    Ok(())
}
fn collect_table_contents(
    table: &toml_edit::Table,
    patches: &mut Vec<(std::ops::Range<usize>, String)>,
) -> Result<(), SourceError> {
    // Table spans cover headings, not all children. Remove each syntactic
    // heading and assignment separately, preserving interleaved unrelated tables.
    if !table.is_implicit() && !table.is_dotted() {
        patches.push((
            table
                .span()
                .ok_or_else(|| invalid("Missing table heading span"))?,
            String::new(),
        ));
    }
    for (keys, value) in table.get_values() {
        let key = keys
            .first()
            .and_then(|key| key.span())
            .ok_or_else(|| invalid("Missing table key span"))?;
        let value = value
            .span()
            .ok_or_else(|| invalid("Missing table value span"))?;
        patches.push((key.start..value.end, String::new()));
    }
    for (_, child) in table.iter() {
        if child.is_array_of_tables() || child.as_table().is_some_and(|child| !child.is_dotted()) {
            collect_table_removals(child, patches)?;
        }
    }
    Ok(())
}
fn json_to_toml(value: serde_json::Value) -> Result<toml_edit::Value, SourceError> {
    Ok(match value {
        serde_json::Value::String(text) => toml_edit::Value::from(text),
        serde_json::Value::Bool(value) => toml_edit::Value::from(value),
        serde_json::Value::Number(value) => toml_edit::Value::from(
            value
                .as_i64()
                .ok_or_else(|| invalid("Invalid table source number"))?,
        ),
        serde_json::Value::Array(values) => toml_edit::Value::Array(
            values
                .into_iter()
                .map(json_to_toml)
                .collect::<Result<toml_edit::Array, _>>()?,
        ),
        serde_json::Value::Object(values) => {
            let mut table = toml_edit::InlineTable::new();
            for (key, value) in values {
                table.insert(&key, json_to_toml(value)?);
            }
            toml_edit::Value::InlineTable(table)
        }
        serde_json::Value::Null => return Err(invalid("Null table source value")),
    })
}

// This scanner locates envelope delimiters only. The immutable TOML parser remains
// the authority for every value/span; quote state avoids treating multiline content
// as a closing delimiter and keeps boundary discovery linear in the input bytes.
fn split_envelope(raw: &str) -> Result<(std::ops::Range<usize>, usize, usize), SourceError> {
    let trimmed = raw
        .trim_start_matches('\u{feff}')
        .trim_start_matches(char::is_whitespace);
    let opening = raw.len() - trimmed.len();
    let (end, mut cursor) = line_end(raw, opening);
    if raw[opening..end].trim_end_matches([' ', '\t']) != "---" || cursor == end {
        return Err(invalid("Missing opening frontmatter delimiter"));
    }
    let header_start = cursor;
    let mut quote: Option<(u8, bool)> = None;
    while cursor < raw.len() {
        let line_start = cursor;
        let (end, next) = line_end(raw, cursor);
        let line = &raw[line_start..end];
        if quote.is_none() && line.trim_end_matches([' ', '\t']) == "---" {
            let body = if raw.as_bytes().get(end) == Some(&b'\r')
                && raw.as_bytes().get(end + 1) == Some(&b'\n')
            {
                end + 2
            } else if matches!(raw.as_bytes().get(end), Some(b'\r' | b'\n')) {
                end + 1
            } else {
                end
            };
            return Ok((header_start..line_start, end, body));
        }
        scan_quotes(line.as_bytes(), &mut quote);
        cursor = next;
    }
    Err(invalid("Missing closing frontmatter delimiter"))
}
fn line_end(raw: &str, start: usize) -> (usize, usize) {
    let bytes = raw.as_bytes();
    let mut end = start;
    while end < bytes.len() && !matches!(bytes[end], b'\r' | b'\n') {
        end += 1;
    }
    let next = if bytes.get(end) == Some(&b'\r') && bytes.get(end + 1) == Some(&b'\n') {
        end + 2
    } else if end < bytes.len() {
        end + 1
    } else {
        end
    };
    (end, next)
}
fn scan_quotes(line: &[u8], quote: &mut Option<(u8, bool)>) {
    let mut i = 0;
    while i < line.len() {
        if let Some((delimiter, multiline)) = *quote {
            if delimiter == b'"' && line[i] == b'\\' {
                i += 2;
                continue;
            }
            if line[i] == delimiter {
                if multiline {
                    if line.get(i..i + 3) == Some(&[delimiter; 3]) {
                        i += 3;
                        while line.get(i) == Some(&delimiter) {
                            i += 1;
                        }
                        *quote = None;
                        continue;
                    }
                } else {
                    *quote = None;
                }
            }
        } else if line[i] == b'#' {
            break;
        } else if matches!(line[i], b'"' | b'\'') {
            let delimiter = line[i];
            let multiline = line.get(i..i + 3) == Some(&[delimiter; 3]);
            *quote = Some((delimiter, multiline));
            if multiline {
                i += 3;
                continue;
            }
        }
        i += 1;
    }
}
#[cfg(test)]
mod tests;
