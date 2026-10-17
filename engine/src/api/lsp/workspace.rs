//! Maps authorized editor documents to session-private virtual buffers.
//! It never grants the language server access to the original filesystem tree.

use crate::api::lsp::{SAKKA_HELPERS_LSP, file_uri_to_path, uri_within_root};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(super) const MAX_BUFFERS: usize = 8 * 1024 * 1024;
const MAX_CHANGES: usize = 256;
const MAX_EDIT_WORK: usize = 32 * 1024 * 1024;
#[derive(Debug, PartialEq)]
pub(super) enum WorkspaceError {
    UnauthorizedUri,
    UnknownUri,
    BufferLimit,
    InvalidChange,
}

struct Document {
    text: String,
    worker: String,
    helpers: Vec<String>,
    helper_bytes: usize,
}
pub(super) struct VirtualWorkspace {
    root: PathBuf,
    private: PathBuf,
    modules: Vec<(String, String)>,
    documents: HashMap<String, Document>,
    clients: HashMap<String, String>,
    bytes: usize,
    next: u64,
}
impl VirtualWorkspace {
    pub fn new(
        root: PathBuf,
        private: PathBuf,
        mut modules: Vec<(String, String)>,
    ) -> Result<Self, WorkspaceError> {
        modules.insert(0, ("sakka.typ".into(), SAKKA_HELPERS_LSP.into()));
        let total = modules
            .iter()
            .try_fold(0usize, |sum, (_, source)| sum.checked_add(source.len()))
            .ok_or(WorkspaceError::BufferLimit)?;
        if total > MAX_BUFFERS {
            return Err(WorkspaceError::BufferLimit);
        }
        Ok(Self {
            root,
            private,
            modules,
            documents: HashMap::new(),
            clients: HashMap::new(),
            bytes: 0,
            next: 0,
        })
    }
    pub fn open(&mut self, uri: &str, text: &str) -> Result<String, WorkspaceError> {
        if uri.len() > 8192 || !uri_within_root(uri, &self.root) {
            return Err(WorkspaceError::UnauthorizedUri);
        }
        if self.documents.contains_key(uri) {
            return Err(WorkspaceError::InvalidChange);
        }
        if self.documents.len() >= 256 {
            return Err(WorkspaceError::BufferLimit);
        }
        let original = file_uri_to_path(uri).ok_or(WorkspaceError::UnauthorizedUri)?;
        let name = original
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(WorkspaceError::UnauthorizedUri)?;
        if !name.ends_with(".typ") {
            return Err(WorkspaceError::UnauthorizedUri);
        }
        let helper_bytes = self
            .modules
            .iter()
            .filter(|(module, _)| !module.eq_ignore_ascii_case(name))
            .map(|(_, source)| source.len())
            .sum::<usize>();
        let needed = text
            .len()
            .checked_add(helper_bytes)
            .and_then(|needed| self.bytes.checked_add(needed))
            .ok_or(WorkspaceError::BufferLimit)?;
        if needed > MAX_BUFFERS {
            return Err(WorkspaceError::BufferLimit);
        }
        self.next = self
            .next
            .checked_add(1)
            .ok_or(WorkspaceError::BufferLimit)?;
        let directory = self.private.join(format!("document-{}", self.next));
        let worker = file_uri(&directory.join(name))?;
        let mut helpers = Vec::new();
        for (module, _) in &self.modules {
            if module.eq_ignore_ascii_case(name) {
                continue;
            }
            let helper = file_uri(&directory.join(module))?;
            let client = file_uri(&original.with_file_name(module))?;
            self.clients.insert(helper.clone(), client);
            helpers.push(helper);
        }
        self.clients.insert(worker.clone(), uri.to_owned());
        self.documents.insert(
            uri.to_owned(),
            Document {
                text: text.to_owned(),
                worker: worker.clone(),
                helpers,
                helper_bytes,
            },
        );
        self.bytes = needed;
        Ok(worker)
    }
    pub fn to_worker_uri(&self, uri: &str) -> Result<String, WorkspaceError> {
        self.documents
            .get(uri)
            .map(|document| document.worker.clone())
            .ok_or(WorkspaceError::UnknownUri)
    }
    pub fn to_client_uri(&self, uri: &str) -> Result<String, WorkspaceError> {
        self.clients
            .get(uri)
            .cloned()
            .ok_or(WorkspaceError::UnknownUri)
    }
    pub fn helper_frames(&self, uri: &str) -> Result<Vec<Value>, WorkspaceError> {
        let document = self.documents.get(uri).ok_or(WorkspaceError::UnknownUri)?;
        document.helpers.iter().map(|helper| {
            let path = file_uri_to_path(helper).ok_or(WorkspaceError::UnknownUri)?;
            let (_, text) = self.modules.iter().find(|(name, _)| Some(std::ffi::OsStr::new(name)) == path.file_name()).ok_or(WorkspaceError::UnknownUri)?;
            Ok(json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":helper,"languageId":"typst","version":1,"text":text}}}))
        }).collect()
    }
    pub fn change(&mut self, uri: &str, changes: &[Value]) -> Result<(), WorkspaceError> {
        let document = self
            .documents
            .get_mut(uri)
            .ok_or(WorkspaceError::UnknownUri)?;
        validate_edit_work(document.text.len(), changes)?;
        let mut text = document.text.clone();
        for change in changes {
            let replacement = change["text"]
                .as_str()
                .ok_or(WorkspaceError::InvalidChange)?;
            let (start, end) = if let Some(range) = change.get("range") {
                (
                    offset(&text, &range["start"])?,
                    offset(&text, &range["end"])?,
                )
            } else {
                (0, text.len())
            };
            if start > end {
                return Err(WorkspaceError::InvalidChange);
            }
            let length = text.len() - (end - start);
            let length = length
                .checked_add(replacement.len())
                .and_then(|length| (self.bytes - document.text.len()).checked_add(length))
                .ok_or(WorkspaceError::BufferLimit)?;
            if length > MAX_BUFFERS {
                return Err(WorkspaceError::BufferLimit);
            }
            text.replace_range(start..end, replacement);
        }
        self.bytes = self.bytes - document.text.len() + text.len();
        document.text = text;
        Ok(())
    }
    pub fn close(&mut self, uri: &str) -> Result<Vec<Value>, WorkspaceError> {
        let document = self
            .documents
            .remove(uri)
            .ok_or(WorkspaceError::UnknownUri)?;
        self.bytes -= document.text.len() + document.helper_bytes;
        self.clients.remove(&document.worker);
        let mut frames = Vec::new();
        for helper in document.helpers {
            self.clients.remove(&helper);
            frames.push(json!({"jsonrpc":"2.0","method":"textDocument/didClose","params":{"textDocument":{"uri":helper}}}));
        }
        Ok(frames)
    }
    #[cfg(test)]
    fn text(&self, uri: &str) -> &str {
        &self.documents[uri].text
    }
}

fn validate_edit_work(mut length: usize, changes: &[Value]) -> Result<(), WorkspaceError> {
    if changes.len() > MAX_CHANGES {
        return Err(WorkspaceError::BufferLimit);
    }
    // Bound parent CPU before cloning or scanning UTF-16 positions. Each
    // range may scan the prefix/line twice and shift the remaining text.
    // Use an upper bound on the evolving size, including replacement bytes;
    // never partially apply a rejected batch.
    let mut work = length;
    for change in changes {
        let replacement = change["text"]
            .as_str()
            .ok_or(WorkspaceError::InvalidChange)?;
        work = length
            .checked_mul(4)
            .and_then(|cost| cost.checked_add(replacement.len()))
            .and_then(|cost| work.checked_add(cost))
            .filter(|work| *work <= MAX_EDIT_WORK)
            .ok_or(WorkspaceError::BufferLimit)?;
        length = if change.get("range").is_some() {
            length
                .checked_add(replacement.len())
                .ok_or(WorkspaceError::BufferLimit)?
        } else {
            replacement.len()
        };
    }
    Ok(())
}

fn file_uri(path: &Path) -> Result<String, WorkspaceError> {
    url::Url::from_file_path(path)
        .map(|url| url.to_string())
        .map_err(|_| WorkspaceError::UnauthorizedUri)
}

fn offset(text: &str, position: &Value) -> Result<usize, WorkspaceError> {
    let line = position["line"]
        .as_u64()
        .ok_or(WorkspaceError::InvalidChange)?;
    let character = position["character"]
        .as_u64()
        .ok_or(WorkspaceError::InvalidChange)?;
    if line > text.len() as u64 || character > text.len() as u64 {
        return Err(WorkspaceError::InvalidChange);
    }
    let mut start = 0;
    for _ in 0..line {
        start += text[start..]
            .find('\n')
            .ok_or(WorkspaceError::InvalidChange)?
            + 1;
    }
    let end = text[start..]
        .find('\n')
        .map_or(text.len(), |end| start + end);
    let line = text[start..end]
        .strip_suffix('\r')
        .unwrap_or(&text[start..end]);
    let mut units = 0;
    for (byte, ch) in line.char_indices() {
        if units == character {
            return Ok(start + byte);
        }
        units += ch.len_utf16() as u64;
        if units > character {
            return Err(WorkspaceError::InvalidChange);
        }
    }
    if units == character {
        Ok(start + line.len())
    } else {
        Err(WorkspaceError::InvalidChange)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn uri(path: &Path) -> String {
        crate::api::settings::path_to_file_uri(path)
    }
    #[test]
    fn session_paths_never_disclose_or_share_authorized_files() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let site = tempfile::tempdir().unwrap();
        let client = uri(&site.path().join("some file.typ"));
        let mut a = VirtualWorkspace::new(
            site.path().canonicalize().unwrap(),
            first.path().to_owned(),
            vec![],
        )
        .unwrap();
        let mut b = VirtualWorkspace::new(
            site.path().canonicalize().unwrap(),
            second.path().to_owned(),
            vec![],
        )
        .unwrap();
        let mapped_a = a.open(&client, "= A").unwrap();
        let mapped_b = b.open(&client, "= B").unwrap();
        assert_ne!(mapped_a, client);
        assert_ne!(mapped_a, mapped_b);
        assert_eq!(a.to_client_uri(&mapped_a).unwrap(), client);
        assert!(b.to_client_uri(&mapped_a).is_err());
        assert!(a.open("file:///outside/secret.typ", "bad").is_err());
        assert_eq!(a.text(&client), "= A");
    }
    #[test]
    fn changes_account_for_utf16_and_closed_buffers_release_capacity() {
        let site = tempfile::tempdir().unwrap();
        let private = tempfile::tempdir().unwrap();
        let mut space = VirtualWorkspace::new(
            site.path().canonicalize().unwrap(),
            private.path().to_owned(),
            vec![],
        )
        .unwrap();
        let client = uri(&site.path().join("post.typ"));
        space.open(&client, "A😀B\r\nnext").unwrap();
        space.change(&client, &[serde_json::json!({"range":{"start":{"line":0,"character":1},"end":{"line":0,"character":3}},"text":"桜"})]).unwrap();
        assert_eq!(space.text(&client), "A桜B\r\nnext");
        assert!(
            space
                .change(
                    &client,
                    &[serde_json::json!({"text":"x".repeat(MAX_BUFFERS + 1)})]
                )
                .is_err()
        );
        assert_eq!(space.text(&client), "A桜B\r\nnext");
        let mapped = space.to_worker_uri(&client).unwrap();
        space.close(&client).unwrap();
        assert!(space.to_client_uri(&mapped).is_err());
        assert!(space.open(&client, "= Again").is_ok());
    }
    #[test]
    fn repeated_edits_cannot_amplify_parent_work_and_leave_document_unchanged() {
        let site = tempfile::tempdir().unwrap();
        let private = tempfile::tempdir().unwrap();
        let mut space = VirtualWorkspace::new(
            site.path().canonicalize().unwrap(),
            private.path().to_owned(),
            vec![],
        )
        .unwrap();
        let client = uri(&site.path().join("post.typ"));
        let text = "x".repeat(4 * 1024 * 1024);
        space.open(&client, &text).unwrap();
        let edit = json!({"range":{"start":{"line":0,"character":text.len()},"end":{"line":0,"character":text.len()}},"text":""});
        for count in [16, 30_000] {
            assert_eq!(
                space.change(&client, &vec![edit.clone(); count]),
                Err(WorkspaceError::BufferLimit)
            );
        }
        assert_eq!(space.text(&client), text);
        assert!(
            space
                .change(&client, &[json!({"text":"= Still editable"})])
                .is_ok()
        );
        let edit = json!({"range":{"start":{"line":0,"character":1},"end":{"line":0,"character":1}},"text":""});
        assert!(space.change(&client, &vec![edit; 128]).is_ok());
        assert_eq!(space.text(&client), "= Still editable");
    }
}
