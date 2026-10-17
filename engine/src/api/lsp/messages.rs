//! Validates editor message state and translates only defined LSP URI fields.
//! Completion resolve metadata is retained server-side with a bounded lifetime.

use crate::api::lsp::{
    framing::MAX_FRAME,
    workspace::{VirtualWorkspace, WorkspaceError},
};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::path::Path;

#[derive(Debug)]
pub(super) enum MessageError {
    Invalid,
    Capacity,
    Workspace(WorkspaceError),
}
impl From<WorkspaceError> for MessageError {
    fn from(error: WorkspaceError) -> Self {
        Self::Workspace(error)
    }
}
impl std::fmt::Display for MessageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid => formatter.write_str("Invalid language-server message"),
            Self::Capacity => formatter.write_str("Language-server message capacity exceeded"),
            Self::Workspace(error) => {
                write!(formatter, "Invalid language-server document: {error:?}")
            }
        }
    }
}

pub(super) struct Bridge {
    workspace: VirtualWorkspace,
    root: std::path::PathBuf,
    pending: HashMap<String, String>,
    initialize: Option<String>,
    initialized: bool,
    resolves: VecDeque<(String, Value, usize)>,
    resolve_bytes: usize,
    nonce: u64,
    next: u64,
}

impl Bridge {
    pub fn new(workspace: VirtualWorkspace, private: &Path) -> Self {
        Self {
            workspace,
            root: private.to_owned(),
            pending: HashMap::new(),
            initialize: None,
            initialized: false,
            resolves: VecDeque::new(),
            resolve_bytes: 0,
            nonce: rand::random(),
            next: 0,
        }
    }
    pub fn initialized(&self) -> bool {
        self.initialized
    }

    pub fn incoming(&mut self, mut message: Value) -> Result<Vec<Value>, MessageError> {
        let method = message["method"]
            .as_str()
            .ok_or(MessageError::Invalid)?
            .to_owned();
        if let Some(id) = message.get("id") {
            let id = request_id(id)?;
            if self.pending.len() >= 256 || self.pending.contains_key(&id) {
                return Err(MessageError::Capacity);
            }
            self.pending.insert(id.clone(), method.clone());
            if method == "initialize" {
                if self.initialize.is_some() {
                    return Err(MessageError::Invalid);
                }
                self.initialize = Some(id);
            }
        }
        if method == "initialize" {
            if self.initialize.is_none() {
                return Err(MessageError::Invalid);
            }
            let framed = super::rewrite_initialize_root(message.to_string().as_bytes(), &self.root)
                .ok_or(MessageError::Invalid)?;
            let start = super::find_header_end(&framed).ok_or(MessageError::Invalid)?;
            let mut message: Value =
                serde_json::from_slice(&framed[start..]).map_err(|_| MessageError::Invalid)?;
            // A remote editor's process id has no meaning inside the worker.
            message["params"]["processId"] = Value::Null;
            return Ok(vec![message]);
        }
        if !self.initialized {
            return Err(MessageError::Invalid);
        }
        let mut before = Vec::new();
        let mut after = Vec::new();
        match method.as_str() {
            "initialized" | "$/cancelRequest" => {}
            "completionItem/resolve" => {
                let params = message["params"]
                    .as_object_mut()
                    .ok_or(MessageError::Invalid)?;
                let data = params.remove("data");
                params.remove("command");
                // Only metadata previously issued by this worker can return to
                // it. Unknown/expired metadata is removed, never interpreted.
                if let Some(token) = data.as_ref().and_then(Value::as_str)
                    && let Some((_, data, _)) = self.resolves.iter().find(|(id, _, _)| id == token)
                {
                    params.insert("data".into(), data.clone());
                }
            }
            "textDocument/didOpen"
            | "textDocument/didChange"
            | "textDocument/didSave"
            | "textDocument/didClose"
            | "textDocument/completion"
            | "textDocument/hover"
            | "textDocument/signatureHelp"
            | "textDocument/definition"
            | "textDocument/typeDefinition"
            | "textDocument/references"
            | "textDocument/documentSymbol"
            | "textDocument/documentHighlight"
            | "textDocument/foldingRange"
            | "textDocument/selectionRange"
            | "textDocument/semanticTokens/full"
            | "textDocument/semanticTokens/range"
            | "textDocument/inlayHint" => {
                let uri = message["params"]["textDocument"]["uri"]
                    .as_str()
                    .ok_or(MessageError::Invalid)?
                    .to_owned();
                let worker = match method.as_str() {
                    "textDocument/didOpen" => {
                        let text = message["params"]["textDocument"]["text"]
                            .as_str()
                            .ok_or(MessageError::Invalid)?;
                        let worker = self.workspace.open(&uri, text)?;
                        before = self.workspace.helper_frames(&uri)?;
                        worker
                    }
                    "textDocument/didChange" => {
                        let changes = message["params"]["contentChanges"]
                            .as_array()
                            .ok_or(MessageError::Invalid)?;
                        self.workspace.change(&uri, changes)?;
                        self.workspace.to_worker_uri(&uri)?
                    }
                    "textDocument/didClose" => {
                        let worker = self.workspace.to_worker_uri(&uri)?;
                        after = self.workspace.close(&uri)?;
                        worker
                    }
                    "textDocument/didSave" => {
                        // Source changes must use didChange so accounting stays
                        // exact; save notifications cannot smuggle a new body.
                        message["params"]
                            .as_object_mut()
                            .ok_or(MessageError::Invalid)?
                            .remove("text");
                        self.workspace.to_worker_uri(&uri)?
                    }
                    _ => self.workspace.to_worker_uri(&uri)?,
                };
                message["params"]["textDocument"]["uri"] = Value::String(worker);
            }
            _ => return Err(MessageError::Invalid),
        }
        before.push(message);
        before.extend(after);
        Ok(before)
    }

    /// Returns (editor message, local reply to a worker request).
    pub fn outgoing(
        &mut self,
        mut message: Value,
    ) -> Result<(Option<Value>, Option<Value>), MessageError> {
        if let Some(method) = message["method"].as_str() {
            if let Some(id) = message.get("id") {
                request_id(id)?;
                return Ok((None, Some(json!({"jsonrpc":"2.0","id":id,"result":null}))));
            }
            if !matches!(
                method,
                "textDocument/publishDiagnostics"
                    | "window/logMessage"
                    | "window/showMessage"
                    | "$/progress"
            ) {
                return Ok((None, None));
            }
            if method == "textDocument/publishDiagnostics" {
                // Diagnostics may race a didClose. Unknown destinations are
                // discarded rather than exposing worker paths to the editor.
                if translate(&self.workspace, &mut message["params"]).is_err() {
                    return Ok((None, None));
                }
            }
            return Ok((Some(message), None));
        }
        let id = request_id(message.get("id").ok_or(MessageError::Invalid)?)?;
        let method = self.pending.remove(&id).ok_or(MessageError::Invalid)?;
        if self.initialize.as_ref() == Some(&id) {
            if message.get("error").is_some() {
                return Err(MessageError::Invalid);
            }
            self.initialized = true;
        }
        if matches!(
            method.as_str(),
            "textDocument/completion" | "completionItem/resolve"
        ) {
            let result = &mut message["result"];
            if let Some(items) = result.as_array_mut() {
                for item in items {
                    self.protect_resolve(item)?;
                }
            } else if let Some(items) = result.get_mut("items").and_then(Value::as_array_mut) {
                for item in items {
                    self.protect_resolve(item)?;
                }
            } else if result.is_object() {
                self.protect_resolve(result)?;
            }
        }
        translate(&self.workspace, &mut message["result"])?;
        Ok((Some(message), None))
    }

    fn protect_resolve(&mut self, item: &mut Value) -> Result<(), MessageError> {
        let Some(object) = item.as_object_mut() else {
            return Err(MessageError::Invalid);
        };
        object.remove("command");
        if let Some(data) = object.remove("data") {
            let length = serde_json::to_vec(&data)
                .map_err(|_| MessageError::Invalid)?
                .len();
            if length > MAX_FRAME {
                return Err(MessageError::Capacity);
            }
            while self.resolve_bytes + length > MAX_FRAME || self.resolves.len() >= 4096 {
                let Some((_, _, size)) = self.resolves.pop_front() else {
                    break;
                };
                self.resolve_bytes -= size;
            }
            self.next = self.next.checked_add(1).ok_or(MessageError::Capacity)?;
            let token = format!("{:016x}-{}", self.nonce, self.next);
            self.resolve_bytes += length;
            self.resolves.push_back((token.clone(), data, length));
            object.insert("data".into(), Value::String(token));
        }
        Ok(())
    }
}

fn request_id(id: &Value) -> Result<String, MessageError> {
    if !(id.is_i64() || id.as_str().is_some_and(|id| id.len() <= 128)) {
        return Err(MessageError::Invalid);
    }
    Ok(id.to_string())
}

fn translate(workspace: &VirtualWorkspace, value: &mut Value) -> Result<(), MessageError> {
    match value {
        Value::Array(items) => {
            for item in items {
                translate(workspace, item)?;
            }
        }
        Value::Object(object) => {
            for (key, value) in object {
                if matches!(key.as_str(), "uri" | "targetUri") {
                    let original = value.as_str().ok_or(MessageError::Invalid)?;
                    *value = Value::String(workspace.to_client_uri(original)?);
                } else if key != "data" {
                    translate(workspace, value)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
#[path = "message_tests.rs"]
mod tests;
